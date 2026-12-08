// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

using System.Globalization;
using System.Net;
using System.Reflection;
using System.Text;
using Dayflower.Core.Display;
using Dayflower.Core.Model;
using Dayflower.Core.Recurrence;

/// <summary>
/// Golden files for the display maths (Dayflower.Core.Display), and for .NET's WebUtility.HtmlDecode, which event
/// descriptions (HtmlText) and meeting links go through.
/// </summary>
internal static partial class Corpus
{
    private sealed record HtmlDecodeCase(string Name, string Text, string Decoded);

    private static void RecordHtmlDecode(string folder)
    {
        var cases = new List<HtmlDecodeCase>();
        void Add(string name, string text) => cases.Add(new HtmlDecodeCase(name, text, WebUtility.HtmlDecode(text)));

        // Every name .NET knows, with a letter either side so names that decode to spaces stay visible.
        foreach (string name in EntityNames())
        {
            Add($"entity: {name}", $"x&{name};y");
        }

        // Names .NET doesn't know: HTML5's additions, and capitals of names it knows in lower case.
        string[] unknown =
        [
            "NewLine", "Tab", "excl", "num", "dollar", "percnt", "lpar", "rpar", "ast", "plus", "comma", "period", "sol",
            "colon", "semi", "equals", "quest", "commat", "lbrack", "bsol", "rbrack", "Hat", "lowbar", "grave", "lbrace",
            "vert", "rbrace", "check", "cross", "star", "bigstar", "hyphen", "dash", "AMP", "Amp", "QUOT", "LT", "GT",
            "COPY", "REG", "TRADE", "NBSP", "Nbsp", "EURO", "foo",
        ];
        foreach (string name in unknown)
        {
            Add($"not an entity: {name}", $"x&{name};y");
        }

        // Where a name starts and ends.
        Add("no ampersand", "plain text, no entities");
        Add("empty", "");
        Add("only an ampersand", "&");
        Add("ampersand at the end", "Tom &");
        Add("ampersand between spaces", "Tom & Jerry");
        Add("no semicolon", "Tom &amp Jerry");
        Add("no semicolon at the end", "&amp");
        Add("another ampersand before the semicolon", "&amp&lt;");
        Add("two ampersands", "&&amp;");
        Add("three ampersands and a semicolon", "&&&;");
        Add("empty name", "&;");
        Add("hash alone", "&#;");
        Add("decoded once only", "&amp;lt;");
        Add("a decoded ampersand doesn't start a name", "&#38;amp;");
        Add("extra semicolon", "&amp;;");
        Add("back to back", "&lt;&gt;&amp;&quot;&apos;");
        Add("nine letters", "&thetasymx;");
        Add("a NUL before the name", "&\0amp;");
        Add("NULs before the name, eight characters in all", "&\0\0\0\0\0amp;");
        Add("NULs before the name, nine characters in all", "&\0\0\0\0\0\0amp;");
        Add("a NUL after the name", "&amp\0;");
        Add("a letter past U+00FF in the name", "&ąmp;");
        Add("a Latin-1 letter in the name", "&ämp;");
        Add("an emoji as the name", "&😀;");
        Add("capitals and small letters are different names", "&Eacute;&eacute;");
        Add("text around, in Polish", "Zażółć &amp; gęślą jaźń");
        Add("emoji around", "😀&amp;😀");
        Add("a description", "<b>Tom &amp; Jerry</b> &mdash; caf&eacute; &euro;10&nbsp;each");
        Add("escaped HTML", "&lt;a href=&quot;https://example.com/?a=1&amp;b=2&quot;&gt;");

        // Numbers: decimal as uint.TryParse(NumberStyles.Integer) reads it, hex with AllowHexSpecifier only.
        Add("decimal", "&#65;");
        Add("decimal with leading zeros", "&#0000065;");
        Add("decimal with thirty leading zeros", "&#" + new string('0', 30) + "65;");
        Add("hex, small x", "&#x41;");
        Add("hex, capital X", "&#X41;");
        Add("hex, small digits", "&#xe5;");
        Add("hex, capital digits", "&#xE5;");
        Add("hex with leading zeros", "&#x0000000041;");
        Add("plus sign", "&#+65;");
        Add("minus zero", "&#-0;");
        Add("minus zeros", "&#-000;");
        Add("minus sign", "&#-65;");
        Add("two signs", "&#+-65;");
        Add("two minus signs on zero", "&#--0;");
        Add("space before", "&# 65;");
        Add("space after", "&#65 ;");
        Add("tab before, newline after", "&#\t65\n;");
        Add("vertical tab, form feed and carriage return around", "&#\v\f\r65\r\f\v;");
        Add("space before the sign", "&# +65;");
        Add("space after the sign", "&#+ 65;");
        Add("no-break space before", "&#\u00A065;");
        Add("ideographic space before", "&#\u300065;");
        Add("a NUL after", "&#65\0;");
        Add("NULs after", "&#65\0\0\0;");
        Add("space then NUL after", "&#65 \0;");
        Add("NUL then space after", "&#65\0 ;");
        Add("NUL before", "&#\065;");
        Add("NUL between digits", "&#6\05;");
        Add("hex, a NUL after", "&#x41\0;");
        Add("hex, space before", "&#x 41;");
        Add("hex, space after", "&#x41 ;");
        Add("hex, plus sign", "&#x+41;");
        Add("hex, minus sign", "&#x-41;");
        Add("hex with 0x", "&#x0x41;");
        Add("decimal with 0x", "&#0x41;");
        Add("hex, no digits", "&#x;");
        Add("hex, capital X, no digits", "&#X;");
        Add("plus sign alone", "&#+;");
        Add("minus sign alone", "&#-;");
        Add("space alone", "&# ;");
        Add("a letter", "&#a;");
        Add("digits then a letter", "&#65a;");
        Add("hex, not a hex digit", "&#xg;");
        Add("hex digits then not a hex digit", "&#x41g;");
        Add("Arabic-Indic digits", "&#٦٥;");
        Add("fullwidth digits", "&#６５;");
        Add("zero", "&#0;");
        Add("hex zero", "&#x0;");
        Add("tab", "&#9;");
        Add("newline", "&#10;");
        Add("carriage return", "&#13;");
        Add("C1 control, not remapped as Windows-1252", "&#128;");
        Add("no-break space", "&#160;");
        Add("last before the surrogates", "&#xD7FF;");
        Add("first surrogate", "&#xD800;");
        Add("last high surrogate", "&#xDBFF;");
        Add("first low surrogate", "&#xDC00;");
        Add("last surrogate", "&#xDFFF;");
        Add("first after the surrogates", "&#xE000;");
        Add("noncharacter U+FFFE", "&#xFFFE;");
        Add("U+FFFF", "&#xFFFF;");
        Add("first past U+FFFF", "&#x10000;");
        Add("emoji in hex", "&#x1F600;");
        Add("emoji in decimal", "&#128512;");
        Add("last code point", "&#x10FFFF;");
        Add("past the last code point", "&#x110000;");
        Add("past the last code point, decimal", "&#1114112;");
        Add("largest uint", "&#4294967295;");
        Add("past the largest uint", "&#4294967296;");
        Add("hex, largest uint", "&#xFFFFFFFF;");
        Add("hex, past the largest uint", "&#x100000000;");
        Add("hex, largest uint after leading zeros", "&#x00000000FFFFFFFF;");
        Add("a surrogate pair as two decimals", "&#55357;&#56832;");
        Add("a surrogate pair as two hex numbers", "&#xD83D;&#xDE00;");
        Add("number without a semicolon", "&#65");
        Add("hex without a semicolon", "&#x41");
        Add("an ampersand inside the number", "&#6&5;");
        Add("number then text", "&#65;BC");

        Write(folder, "html-decode", cases);
    }

    /// <summary>
    /// Every named entity WebUtility.HtmlDecode knows, read from its private table (keyed by the name's characters
    /// packed into a ulong, last character in the low byte), each checked to decode as the table says.
    /// </summary>
    private static List<string> EntityNames()
    {
        var table = typeof(WebUtility).Assembly.GetType("System.Net.WebUtility+HtmlEntities")
            ?.GetField("s_lookupTable", BindingFlags.NonPublic | BindingFlags.Static)
            ?.GetValue(null) as IDictionary<ulong, char>
            ?? throw new InvalidOperationException("WebUtility's entity table has moved; update EntityNames.");
        var names = new List<string>();
        foreach (var (key, value) in table)
        {
            var name = new StringBuilder();
            for (ulong rest = key; rest != 0; rest >>= 8)
            {
                name.Insert(0, (char)(rest & 0xFF));
            }

            if (WebUtility.HtmlDecode($"&{name};") != value.ToString())
            {
                throw new InvalidOperationException($"&{name}; doesn't decode to U+{(int)value:X4} as the table says.");
            }

            names.Add(name.ToString());
        }

        return names;
    }

    // ---- Dayflower.Core.Display ---------------------------------------------------------------------------------
    //
    // Cases that depend on a time zone record the UTC offsets .NET used, as "zone when offset", at instants ("...Z")
    // and at the wall-clock times it placed in the zone, so the Rust tests can tell zone data that differs
    // (docs/RUST-PORT.md, section 8, 2026-12-07) from code that does. .NET takes zone rules from Windows on the
    // recording PC, so those offsets can change with a Windows update.

    private sealed record HtmlTextCase(string Name, string? Html, string Text);

    /// <summary>
    /// LocalSpan.Of over one event's start and end, viewed in <c>Zone</c>; <c>Offsets</c> has the zone's offsets at a
    /// timed start and end. The span's members are recorded from the span itself, Overlaps and OverlapsDays for ranges
    /// around it, written as "from to result". <c>Error</c> is the exception .NET threw.
    /// </summary>
    private sealed record LocalSpanCase(
        string Name, string Start, string End, string Zone, IReadOnlyList<string> Offsets,
        string? SpanStart = null, string? SpanEnd = null, bool? IsAllDay = null, bool? IsAllDayLike = null,
        string? FirstDay = null, string? LastDay = null, IReadOnlyList<string>? Overlaps = null,
        IReadOnlyList<string>? OverlapsDays = null, string? Error = null);

    /// <summary>
    /// LocalDays.StartUtc; <c>InvalidMidnight</c> is whether .NET found midnight skipped. <c>Offsets</c> has the
    /// wall-clock times .NET placed in the zone (midnight, and an hour later where midnight is skipped) and the instant
    /// it gave.
    /// </summary>
    private sealed record LocalDayCase(
        string Name, string Day, string Zone, bool InvalidMidnight, IReadOnlyList<string> Offsets, string? Utc,
        string? Error = null);

    /// <summary>LaneLayout.Arrange: spans as "index first last", placements as "index lane", in the order returned.</summary>
    private sealed record LaneCase(string Name, IReadOnlyList<string> Spans, IReadOnlyList<string> Placements);

    /// <summary>
    /// TimeGridLayout.Arrange: minutes as .NET's round-trip text ("R"), so NaN, infinities and -0 survive; slots as
    /// "index start end", placements as "index column columns", in the order returned.
    /// </summary>
    private sealed record TimeGridCase(
        string Name, string MinimumMinutes, IReadOnlyList<string> Slots, IReadOnlyList<string> Placements);

    /// <summary>
    /// One occurrence given to DuplicateMerger: its event's key, iCalendar UID, organiser (<c>OrganizerIsSelf</c>, none
    /// when null) and the user's own attendee entry (none when <c>SelfResponse</c> is null).
    /// </summary>
    private sealed record MergeInput(
        string Account, string Calendar, string Id, string? Uid, bool? OrganizerIsSelf, string? SelfResponse,
        bool SelfIsOrganizer, string Start, string End, string? OriginalStart);

    /// <summary>
    /// DuplicateMerger.Merge, accounts ordered as <c>AccountOrder</c> lists them (others last, as the app has it). Each
    /// group is its copies as indexes into <c>Occurrences</c>, primary first.
    /// </summary>
    private sealed record MergeCase(
        string Name, IReadOnlyList<string> AccountOrder, IReadOnlyList<MergeInput> Occurrences, IReadOnlyList<string> Groups);

    /// <summary>WorldClock.Read; <c>Offsets</c> has the two zones' offsets at <c>Now</c>.</summary>
    private sealed record WorldClockCase(
        string Name, string Now, string Zone, string Home, string Time, string Difference, int DayOffset,
        IReadOnlyList<string> Offsets);

    /// <summary>
    /// One city zone from <c>From</c> to <c>To</c>: its offset at the start, every change after it as "instant offset",
    /// and WorldClock.Read against UTC as "now time difference day-offset" a second before and at each change, and in
    /// January and July of 2010, 2026 and 2030.
    /// </summary>
    private sealed record ZoneSweepCase(
        string Zone, string From, string To, string StartOffset, IReadOnlyList<string> Changes,
        IReadOnlyList<string> Readings);

    /// <summary>WorldClock.FormatDifference (a TimeSpan in ticks) or WorldClock.FormatDay.</summary>
    private sealed record ClockTextCase(long? DifferenceTicks, int? DayOffset, string? Text);

    private sealed record CityCase(string Name, string Country, string ZoneId);

    /// <summary>Cities.Find, sorted with the invariant culture the recorder runs in; the app uses the user's.</summary>
    private sealed record CitySearchCase(string Query, int Limit, IReadOnlyList<string> Names);

    private static void RecordDisplay(string folder)
    {
        Write(folder, "display-html", HtmlTextCases());
        Write(folder, "display-spans", LocalSpanCases());
        Write(folder, "display-local-days", LocalDayCases());
        Write(folder, "display-lanes", LaneCases());
        Write(folder, "display-time-grid", TimeGridCases());
        Write(folder, "display-merge", MergeCases());
        Write(folder, "display-world-clock", WorldClockCases());
        Write(folder, "display-zone-sweep", ZoneSweepCases());
        Write(folder, "display-clock-text", ClockTextCases());
        Write(folder, "display-cities", Cities.All.Select(c => new CityCase(c.Name, c.Country, c.ZoneId)).ToList());
        Write(folder, "display-city-search", CitySearchCases());
    }

    private static List<HtmlTextCase> HtmlTextCases()
    {
        var cases = new List<HtmlTextCase>();
        void Add(string name, string? html) => cases.Add(new HtmlTextCase(name, html, HtmlText.ToPlainText(html)));

        // The C# tests' own rows (HtmlTextTests).
        Add("test: line breaks", "Agenda:<br>1. Intro<br/>2. Demo");
        Add("test: tags and entities", "<b>Bold</b> &amp; <i>italic</i>&nbsp;text");
        Add("test: list", "<ul><li>One</li><li>Two</li></ul>");
        Add("test: link with a label", "Join <a href=\"https://zoom.us/j/1\">here</a>");
        Add("test: link whose label is its address", "<a href=\"https://zoom.us/j/1\">https://zoom.us/j/1</a>");
        Add("test: paragraphs", "<p>One</p><p>Two</p>");
        Add("test: table", "<table><tr><td>Segue</td><td>5 min</td></tr><tr><td>Scorecard</td><td>5 min</td></tr></table>");
        Add("test: blank lines", "Plain text\n\n\n\nwith gaps");
        Add("test: null", null);

        // Nothing to show: IsNullOrWhiteSpace and Trim, on every kind of white space.
        Add("empty", "");
        Add("spaces", "   ");
        Add("tab and newline", "\t\n");
        Add("raw no-break space", "\u00A0");
        Add("no-break space entity", "&nbsp;");
        Add("only tags", "<p><br></p>");
        Add("trimmed: em space and ideographic space", "\u2003x\u3000");
        Add("trimmed: next line and line separator", "\u0085x\u2028");
        Add("trimmed: Ogham space mark and narrow no-break space", "\u1680x\u202F");
        Add("not trimmed: zero-width space", "\u200Bx\u200B");
        Add("not trimmed: byte order mark", "\uFEFFx\uFEFF");
        Add("not trimmed: Mongolian vowel separator", "\u180Ex\u180E");
        Add("information separators: control characters, not white space", "\u001Cx\u001F");
        Add("trimmed after decoding: em space entity", "&emsp;x&#x3000;");

        // Line breaks.
        Add("br, capitals", "a<BR>b");
        Add("br, mixed case and slash", "a<Br/>b");
        Add("br with a space and slash", "a<br />b");
        Add("br with a tab", "a<br\t/>b");
        Add("br with spaces before the end", "a<br  >b");
        Add("br with a no-break space", "a<br\u00A0/>b");
        Add("br with an em space", "a<br\u2003/>b");
        Add("br with next line", "a<br\u0085>b");
        Add("not br: brx", "a<brx>b");
        Add("br with a dotted capital I is just a tag", "a<bİr>b");

        // Ends of blocks.
        Add("block ends, capitals and spaces", "a</P >b</DIV\n>c</H6>d");
        Add("block ends: every kind", "1</p>2</div>3</h1>4</h2>5</h3>6</h4>7</h5>8</h6>9</ul>10</ol>11</tr>12</table>13");
        Add("not a block end: h7 and pre", "a</h7>b</pre>c");
        Add("block end with a dotted capital I", "a</dİv>b");
        Add("block end with a dotless i", "a</dıv>b");
        Add("block end with a capital I", "a</dIV>b");

        // Table cells.
        Add("cells, capitals", "a</TD>b</tH>c");
        Add("cell then the end", "a</td>");
        Add("cells then blank lines", "a</td>\n\n\nb");
        Add("cell then an em space and newline", "a</td>\u2003\nb");
        Add("cell then an ideographic space at the end", "a</td>\u3000");
        Add("two cells in a row", "a</td></td>b");
        Add("written middle dots", "a · \nb · ");
        Add("not a cell end", "a</t d>b");

        // List items.
        Add("list item with attributes", "<UL><LI class=\"x\">One</LI></UL>");
        Add("link element read as a list item", "a<link rel=\"stylesheet\">b");
        Add("list item with a dotted capital I", "a<lİ>b");
        Add("list item with a dotless i", "a<lı>b");
        Add("unclosed list items", "<ol><li>One<li>Two</ol>");
        Add("nested lists", "<ul><li>One<ul><li>One a</li></ul></li><li>Two</li></ul>");

        // Links.
        Add("link", "<a href=\"https://example.com\">Example</a>");
        Add("link, capitals", "<A HREF=\"https://example.com\">Example</A>");
        Add("link in single quotes isn't one", "<a href='https://example.com'>Example</a>");
        Add("data-href before href", "<a data-href=\"https://example.com/a\" href=\"https://example.com/b\">x</a>");
        Add("href before data-href: the last one wins", "<a href=\"https://example.com/b\" data-href=\"https://example.com/a\">x</a>");
        Add("newline after a", "<a\nhref=\"https://example.com\">x</a>");
        Add("no-break space after a", "<a\u00A0href=\"https://example.com\">x</a>");
        Add("no space after a", "<ahref=\"https://example.com\">x</a>");
        Add("tags in the label", "<a href=\"https://example.com\"><b>Bold</b> label</a>");
        Add("label over two lines", "<a href=\"https://example.com\">two\nlines</a>");
        Add("blank label", "<a href=\"https://example.com\">  </a>");
        Add("label that is a no-break space", "<a href=\"https://example.com\">&nbsp;</a>");
        Add("label equal to the address once decoded", "<a href=\"https://example.com/?a=1&amp;b=2\">https://example.com/?a=1&amp;b=2</a>");
        Add("label equal to the address with spaces", "<a href=\"https://example.com\"> https://example.com </a>");
        Add("label equal to the address but for case", "<a href=\"https://example.com\">HTTPS://EXAMPLE.COM</a>");
        Add("address decoded twice", "<a href=\"https://example.com/?a=1&amp;amp;b=2\">x</a>");
        Add("address with an escaped tag, removed after decoding", "<a href=\"https://example.com/?q=&lt;b&gt;x\">y</a>");
        Add("empty address", "<a href=\"\">empty</a>");
        Add("unclosed link", "<a href=\"https://example.com\">unclosed");
        Add("two links", "<a href=\"https://example.com/1\">one</a> and <a href=\"https://example.com/2\">two</a>");
        Add("a link inside a link", "<a href=\"https://example.com/1\">one <a href=\"https://example.com/2\">two</a>");
        Add("emoji in the label and address", "<a href=\"https://example.com/😀\">😀 smile</a>");
        Add("other attributes", "<a target=\"_blank\" href=\"https://example.com\" rel=\"noopener\">Join</a>");
        Add("closing tag with a space", "<a href=\"https://example.com\">x</a >y</a>");

        // Tags and what's left of them.
        Add("tag with attributes", "<span style=\"color: red\">red</span>");
        Add("angle brackets around words", "a < b > c");
        Add("unclosed tag", "a <b c");
        Add("empty tag", "a<>b");
        Add("comment", "a<!-- note -->b");
        Add("escaped tag stays", "&lt;b&gt;bold&lt;/b&gt;");
        Add("escaped entity decoded once", "&amp;nbsp;");
        Add("no-break space as a number", "a&#160;b");

        // Blank lines and spaces at line ends.
        Add("spaces before a newline", "a  \nb");
        Add("tab before a newline", "a\t\nb");
        Add("spaces and tabs before a newline at the end", "a \t \n");
        Add("no-break space before a newline", "a&nbsp;\nb");
        Add("em space before a newline", "a\u2003\nb");
        Add("Windows line ends", "a\r\nb\r\n\r\n\r\n\r\nc");
        Add("a lone carriage return", "a\rb");
        Add("three newlines", "a\n\n\nb");
        Add("empty paragraphs", "<p>a</p><p></p><p></p><p>b</p>");

        // A description as Google writes one.
        Add("description", "<b>Agenda</b><br><ul><li>Intro</li><li>Demo&nbsp;&amp; Q&amp;A</li></ul><br>Join: <a href=\"https://meet.example.com/abc-defg-hij\">https://meet.example.com/abc-defg-hij</a><br>Notes: <a href=\"https://docs.example.com/d/1\">Meeting notes</a>");
        Add("astral characters", "😀<br>😀</td>😀");
        return cases;
    }

    private static List<LocalSpanCase> LocalSpanCases()
    {
        var cases = new List<LocalSpanCase>();
        void Add(string name, string start, string end, string zone)
        {
            var tz = Zone(zone);
            EventTime s = Time(start, null), e = Time(end, null);
            var offsets = new[] { s.DateTime, e.DateTime }.OfType<DateTimeOffset>().Select(m => InstantOffset(zone, tz, m)).ToList();
            LocalSpan span;
            try
            {
                span = LocalSpan.Of(s, e, tz);
            }
            catch (ArgumentOutOfRangeException ex)
            {
                cases.Add(new LocalSpanCase(name, start, end, zone, offsets, Error: ex.GetType().Name));
                return;
            }

            var overlaps = new List<string>();
            void Between(TimeSpan from, bool fromEnd, TimeSpan to, bool toEnd)
            {
                var (f, t) = (Shift(fromEnd ? span.End : span.Start, from), Shift(toEnd ? span.End : span.Start, to));
                if (f is { } a && t is { } b)
                {
                    overlaps.Add($"{WallText(a)} {WallText(b)} {span.Overlaps(a, b)}");
                }
            }

            var (hour, second) = (TimeSpan.FromHours(1), TimeSpan.FromSeconds(1));
            Between(-hour, false, TimeSpan.Zero, false);
            Between(-hour, false, second, false);
            Between(TimeSpan.Zero, false, TimeSpan.Zero, false);
            Between(TimeSpan.Zero, false, second, false);
            Between(second, false, 2 * second, false);
            Between(TimeSpan.Zero, false, TimeSpan.Zero, true);
            Between(-second, true, TimeSpan.Zero, true);
            Between(TimeSpan.Zero, true, TimeSpan.Zero, true);
            Between(TimeSpan.Zero, true, hour, true);

            var days = new List<string>();
            void Days(DateOnly? first, DateOnly? afterLast)
            {
                if (first is { } a && afterLast is { } b)
                {
                    days.Add($"{Text(a)} {Text(b)} {span.Overlaps(a, b)}");
                }
            }

            for (int offset = -1; offset <= span.LastDay.DayNumber - span.FirstDay.DayNumber + 1 && offset < 10; offset++)
            {
                Days(AddDays(span.FirstDay, offset), AddDays(span.FirstDay, offset + 1));
            }

            Days(span.FirstDay, span.FirstDay);
            Days(AddDays(span.FirstDay, -2), AddDays(span.LastDay, 2));
            cases.Add(new LocalSpanCase(
                name, start, end, zone, offsets, WallText(span.Start), WallText(span.End), span.IsAllDay,
                span.IsAllDayLike, Text(span.FirstDay), Text(span.LastDay), overlaps, days));
        }

        // The C# tests' own cases (LocalSpanTests).
        Add("test: timed event is shown in the viewer's zone", "2026-11-06T15:00:00Z", "2026-11-06T16:00:00Z", Warsaw);
        Add("test: all-day event covers its days", "2026-11-09", "2026-11-11", Warsaw);
        Add("test: timed event of a day or more goes in the all-day area", "2026-11-20T00:00:00+01:00", "2026-11-21T00:00:00+01:00", Warsaw);
        Add("test: event ending at midnight doesn't touch the next day", "2026-11-06T22:00:00+01:00", "2026-11-07T00:00:00+01:00", Warsaw);

        // Timed events in other zones.
        Add("New York", "2026-11-06T15:00:00Z", "2026-11-06T16:30:00Z", NewYork);
        Add("Kolkata, half-hour offset", "2026-11-06T15:00:00Z", "2026-11-06T16:00:00Z", "Asia/Kolkata");
        Add("Kathmandu, quarter-hour offset, across midnight", "2026-11-06T18:00:00Z", "2026-11-06T18:30:00Z", "Asia/Kathmandu");
        Add("Tokyo, already the next day", "2026-11-06T20:00:00Z", "2026-11-06T21:00:00Z", "Asia/Tokyo");
        Add("UTC", "2026-11-06T15:00:00Z", "2026-11-06T16:00:00Z", "Etc/UTC");
        Add("written in another offset", "2026-11-06T10:00:00-08:00", "2026-11-06T11:00:00-08:00", Warsaw);

        // Clock changes: wall-clock times, compared as wall-clock times.
        Add("Warsaw spring change: two real hours, three on the clock", "2026-03-29T00:30:00+01:00", "2026-03-29T03:30:00+02:00", Warsaw);
        Add("Warsaw spring change: 23 real hours fill a day on the clock", "2026-03-29T00:00:00+01:00", "2026-03-30T00:00:00+02:00", Warsaw);
        Add("Warsaw autumn change: 25 real hours fill a day on the clock", "2026-10-25T00:00:00+02:00", "2026-10-26T00:00:00+01:00", Warsaw);
        Add("Warsaw autumn change: 24.5 real hours, 23.5 on the clock", "2026-10-25T00:00:00+02:00", "2026-10-25T23:30:00+01:00", Warsaw);
        Add("Warsaw autumn change: through the repeated hour", "2026-10-25T00:30:00+02:00", "2026-10-25T02:30:00+01:00", Warsaw);
        Add("Warsaw autumn change: ends in the second pass, before its start on the clock", "2026-10-25T02:40:00+02:00", "2026-10-25T02:10:00+01:00", Warsaw);
        Add("New York spring change", "2026-03-08T01:30:00-05:00", "2026-03-08T03:30:00-04:00", NewYork);
        Add("Santiago: midnight skipped", "2026-09-05T23:30:00-04:00", "2026-09-06T01:30:00-03:00", "America/Santiago");
        Add("Cairo: midnight skipped", "2026-04-23T23:30:00+02:00", "2026-04-24T01:30:00+03:00", "Africa/Cairo");
        Add("Adelaide autumn change", "2026-04-05T01:30:00+10:30", "2026-04-05T03:30:00+09:30", "Australia/Adelaide");

        // Lengths.
        Add("no length", "2026-11-06T10:00:00+01:00", "2026-11-06T10:00:00+01:00", Warsaw);
        Add("no length at midnight", "2026-11-06T00:00:00+01:00", "2026-11-06T00:00:00+01:00", Warsaw);
        Add("ends before it starts", "2026-11-06T10:00:00+01:00", "2026-11-06T09:00:00+01:00", Warsaw);
        Add("one second", "2026-11-06T10:00:00+01:00", "2026-11-06T10:00:01+01:00", Warsaw);
        Add("a day from noon", "2026-11-06T12:00:00+01:00", "2026-11-07T12:00:00+01:00", Warsaw);
        Add("a day less a second", "2026-11-06T12:00:00+01:00", "2026-11-07T11:59:59+01:00", Warsaw);
        Add("two days, midnight to midnight", "2026-11-06T00:00:00+01:00", "2026-11-08T00:00:00+01:00", Warsaw);

        // All-day events, and all-day and timed mixed.
        Add("all-day: one day", "2026-11-06", "2026-11-07", Warsaw);
        Add("all-day: ends on its first day", "2026-11-06", "2026-11-06", Warsaw);
        Add("all-day: ends before it starts", "2026-11-06", "2026-11-04", Warsaw);
        Add("all-day: the zone doesn't matter", "2026-11-06", "2026-11-08", "Pacific/Auckland");
        Add("all-day: across the spring change", "2026-03-29", "2026-03-30", Warsaw);
        Add("all-day start, timed end", "2026-11-06", "2026-11-09T12:00:00+01:00", Warsaw);
        Add("timed start, all-day end", "2026-11-06T10:00:00+01:00", "2026-11-09", Warsaw);

        // The ends of the range: .NET clamps to its first moment, and throws past its last day.
        Add("range: year 1, before .NET's first moment in the viewer's zone", "0001-01-01T02:00:00Z", "0001-01-01T06:00:00Z", "Etc/GMT+5");
        Add("range: year 1, start and end before it", "0001-01-01T01:00:00Z", "0001-01-01T03:00:00Z", "Etc/GMT+5");
        Add("range: year 1, ahead of UTC", "0001-01-01T00:00:00Z", "0001-01-01T01:00:00Z", "Etc/GMT-9");
        Add("range: near jiff's last moment", "9999-12-30T21:00:00Z", "9999-12-30T22:00:00Z", "Etc/GMT-14");
        Add("range: all-day on the first day", "0001-01-01", "0001-01-02", "Etc/UTC");
        Add("range: all-day on the day before the last", "9999-12-30", "9999-12-31", "Etc/UTC");
        Add("range: all-day on the last day, ending on it", "9999-12-31", "9999-12-31", "Etc/UTC");
        Add("range: all-day on the last day, timed end", "9999-12-31", "2026-01-01T00:00:00Z", "Etc/UTC");
        return cases;
    }

    private static List<LocalDayCase> LocalDayCases()
    {
        var cases = new List<LocalDayCase>();
        void Add(string name, DateOnly day, string zone)
        {
            var tz = Zone(zone);
            var midnight = day.ToDateTime(TimeOnly.MinValue);
            bool invalid = tz.IsInvalidTime(midnight);
            var offsets = new List<string> { WallOffset(zone, tz, midnight) };
            if (invalid)
            {
                offsets.Add(WallOffset(zone, tz, midnight.AddHours(1)));
            }

            try
            {
                var utc = LocalDays.StartUtc(day, tz);
                offsets.Add(InstantOffset(zone, tz, utc));
                cases.Add(new LocalDayCase(name, Text(day), zone, invalid, offsets, UtcText(utc)));
            }
            catch (ArgumentException e)
            {
                cases.Add(new LocalDayCase(name, Text(day), zone, invalid, offsets, null, e.GetType().Name));
            }
        }

        // The C# tests' own cases (LocalSpanTests.Local_midnight_converts_to_utc).
        Add("test: winter in Warsaw", new DateOnly(2026, 11, 6), Warsaw);
        Add("test: summer in Warsaw", new DateOnly(2026, 7, 6), Warsaw);

        // Midnight skipped or repeated.
        Add("Santiago: midnight skipped", new DateOnly(2026, 9, 6), "America/Santiago");
        Add("Santiago: the hour before midnight repeated", new DateOnly(2026, 4, 5), "America/Santiago");
        Add("Cairo: midnight skipped", new DateOnly(2026, 4, 24), "Africa/Cairo");
        Add("Cairo: the hour before midnight repeated", new DateOnly(2026, 10, 30), "Africa/Cairo");
        Add("Tehran: midnight skipped", new DateOnly(2021, 3, 22), "Asia/Tehran");
        Add("Tehran: the hour before midnight repeated", new DateOnly(2021, 9, 22), "Asia/Tehran");
        Add("Azores: midnight repeated", new DateOnly(2026, 10, 25), "Atlantic/Azores");
        Add("Havana: the autumn change", new DateOnly(2026, 11, 1), "America/Havana");
        Add("Apia: the day the date line moved", new DateOnly(2011, 12, 30), "Pacific/Apia");

        // Every city zone: two days of 2026, and the day of each change in 2026 with the day before.
        foreach (string zone in CityZones())
        {
            var tz = Zone(zone);
            var days = new SortedSet<DateOnly> { new(2026, 1, 15), new(2026, 7, 15) };
            foreach (var (instant, _) in Changes(tz, new DateTimeOffset(2026, 1, 1, 0, 0, 0, TimeSpan.Zero), new DateTimeOffset(2027, 1, 1, 0, 0, 0, TimeSpan.Zero)))
            {
                var local = DateOnly.FromDateTime(TimeZoneInfo.ConvertTime(instant, tz).DateTime);
                days.Add(local);
                days.Add(local.AddDays(-1));
            }

            foreach (var day in days)
            {
                Add($"zone: {zone} {Text(day)}", day, zone);
            }
        }

        // The ends of the range.
        Add("range: the first day, ahead of UTC", new DateOnly(1, 1, 1), "Etc/GMT-9");
        Add("range: the first day, behind UTC", new DateOnly(1, 1, 1), "Etc/GMT+5");
        Add("range: the last day in UTC", new DateOnly(9999, 12, 31), "Etc/UTC");
        Add("range: the last day, 12 hours behind UTC", new DateOnly(9999, 12, 31), "Etc/GMT+12");
        Add("range: the last day, 14 hours ahead of UTC", new DateOnly(9999, 12, 31), "Etc/GMT-14");
        Add("range: the day before the last, 12 hours behind UTC", new DateOnly(9999, 12, 30), "Etc/GMT+12");
        return cases;
    }

    private static List<LaneCase> LaneCases()
    {
        var cases = new List<LaneCase>();
        void Add(string name, params DaySpan[] spans) => cases.Add(new LaneCase(
            name,
            spans.Select(s => $"{s.Index} {s.FirstDay} {s.LastDay}").ToList(),
            LaneLayout.Arrange(spans).Select(p => $"{p.Index} {p.Lane}").ToList()));

        Add("test: items take the first free lane in the order given", new(0, 0, 2), new(1, 1, 1), new(2, 3, 4), new(3, 2, 3));
        Add("none");
        Add("one", new DaySpan(0, 3, 3));
        Add("the same span three times", new(0, 1, 2), new(1, 1, 2), new(2, 1, 2));
        Add("touching on a day", new(0, 0, 1), new(1, 1, 2));
        Add("next to each other", new(0, 0, 1), new(1, 2, 3));
        Add("a lower lane frees up", new(0, 0, 6), new(1, 0, 1), new(2, 2, 3), new(3, 4, 6));
        Add("indexes as given", new(7, 0, 2), new(3, 1, 1), new(9, 2, 4));
        Add("negative days", new(0, -3, -1), new(1, -1, 0), new(2, 1, 2));
        Add("last day before first day", new(0, 3, 1), new(1, 2, 2), new(2, 0, 0));

        var random = new Random(2026);
        for (int n = 1; n <= 20; n++)
        {
            var spans = new DaySpan[random.Next(1, 11)];
            for (int i = 0; i < spans.Length; i++)
            {
                int first = random.Next(0, 7);
                spans[i] = new DaySpan(i, first, Math.Min(6, first + random.Next(0, 4)));
            }

            Add($"generated {n}", spans);
        }

        return cases;
    }

    private static List<TimeGridCase> TimeGridCases()
    {
        var cases = new List<TimeGridCase>();
        void AddWith(string name, double minimum, params (double Start, double End)[] slots)
        {
            var list = slots.Select((s, i) => new TimeSlot(i, s.Start, s.End)).ToList();
            cases.Add(new TimeGridCase(
                name,
                Round(minimum),
                list.Select(s => $"{s.Index} {Round(s.StartMinutes)} {Round(s.EndMinutes)}").ToList(),
                TimeGridLayout.Arrange(list, minimum).Select(p => $"{p.Index} {p.Column} {p.Columns}").ToList()));
        }

        void Add(string name, params (double, double)[] slots) => AddWith(name, 20, slots);

        // The C# tests' own cases (TimeGridLayoutTests).
        Add("test: separate events take the full width", (540, 600), (600, 660));
        Add("test: clashing events share the width", (540, 600), (570, 630), (600, 660));
        Add("test: chain of overlaps forms one group", (540, 660), (560, 580), (600, 620), (610, 640));
        Add("test: very short events count with their drawn size", (540, 545), (550, 600));

        Add("none");
        Add("one", (540, 600));
        Add("the same slot three times", (540, 600), (540, 600), (540, 600));
        Add("same start, longest first", (540, 570), (540, 660), (540, 600));
        Add("given out of order", (600, 660), (540, 600), (570, 630));
        Add("two groups", (540, 600), (570, 630), (700, 760), (720, 780), (730, 790));
        Add("a column frees up inside a group", (540, 720), (540, 560), (570, 590), (600, 620));
        Add("ends before it starts", (600, 540), (590, 610));
        Add("no length", (540, 540), (540, 540), (550, 550));
        Add("fractions", (540.5, 560.25), (560.25, 600), (580.125, 581));
        Add("minus zero and zero start together", (-0.0, 60), (0.0, 60), (-0.0, 30));
        Add("NaN start", (double.NaN, 600), (540, 600), (560, 620));
        Add("NaN end", (540, double.NaN), (550, 600), (700, 720));
        Add("infinite start and end", (double.NegativeInfinity, 600), (540, double.PositiveInfinity), (700, 720));
        AddWith("no minimum", 0, (540, 545), (550, 600));
        AddWith("minimum of 30", 30, (540, 545), (560, 600), (575, 600));
        AddWith("negative minimum", -10, (540, 540), (540, 545), (545, 550));
        AddWith("NaN minimum", double.NaN, (540, 545), (550, 600));

        var random = new Random(2026);
        for (int n = 1; n <= 20; n++)
        {
            var slots = new (double, double)[random.Next(1, 9)];
            for (int i = 0; i < slots.Length; i++)
            {
                double start = 480 + 5 * random.Next(0, 120);
                slots[i] = (start, start + 5 * random.Next(0, 25));
            }

            Add($"generated {n}", slots);
        }

        return cases;
    }

    private static List<MergeCase> MergeCases()
    {
        var cases = new List<MergeCase>();
        string[] personalThenWork = ["personal", "work"];
        void Add(string name, string[] accountOrder, params MergeInput[] inputs)
        {
            var occurrences = inputs.Select(ToOccurrence).ToList();
            var merged = DuplicateMerger.Merge(occurrences, a => Array.IndexOf(accountOrder, a) is var i and >= 0 ? i : int.MaxValue);
            var groups = new List<string>();
            foreach (var group in merged)
            {
                if (!ReferenceEquals(group.Primary, group.Copies[0]))
                {
                    throw new InvalidOperationException($"{name}: the primary isn't the first copy.");
                }

                groups.Add(string.Join(' ', group.Copies.Select(c => occurrences.FindIndex(o => ReferenceEquals(o, c)))));
            }

            cases.Add(new MergeCase(name, accountOrder, inputs, groups));
        }

        MergeInput Copy(string account, string calendar, string? response, bool organizer = false,
                        string? uid = "meeting@example.com", string start = "2026-11-06T10:00:00+01:00",
                        string end = "2026-11-06T11:00:00+01:00", string? originalStart = null) =>
            new(account, calendar, "m", uid, organizer, response, organizer, start, end, originalStart);

        // The C# tests' own cases (DuplicateMergerTests).
        Add("test: same meeting on two accounts shows once with both copies", personalThenWork,
            Copy("personal", "p", "NeedsAction"), Copy("work", "w", "Accepted"));
        Add("test: organiser's copy wins", personalThenWork,
            Copy("personal", "p", "Accepted"), Copy("work", "w", "Accepted", organizer: true));
        Add("test: ties go to the earlier account", personalThenWork,
            Copy("work", "w", "Accepted"), Copy("personal", "p", "Accepted"));
        Add("test: different meetings and events without a uid stay apart", personalThenWork,
            Copy("personal", "p", null, uid: "a@example.com"), Copy("work", "w", null, uid: "b@example.com"),
            Copy("work", "w2", null, uid: ""), Copy("work", "w3", null, uid: ""));
        Add("test: occurrences of one series stay apart", personalThenWork,
            new MergeInput("google:1", "primary", "s", "series@example.com", null, null, false, "2026-11-02T09:00:00+01:00", "2026-11-02T09:15:00+01:00", "2026-11-02T09:00:00+01:00"),
            new MergeInput("google:1", "primary", "s", "series@example.com", null, null, false, "2026-11-03T09:00:00+01:00", "2026-11-03T09:15:00+01:00", "2026-11-03T09:00:00+01:00"),
            new MergeInput("google:1", "primary", "s", "series@example.com", null, null, false, "2026-11-04T09:00:00+01:00", "2026-11-04T09:15:00+01:00", "2026-11-04T09:00:00+01:00"));

        // Which copy leads.
        Add("rank: needs action beats declined", personalThenWork, Copy("personal", "p", "Declined"), Copy("work", "w", "NeedsAction"));
        Add("rank: tentative beats needs action", personalThenWork, Copy("personal", "p", "NeedsAction"), Copy("work", "w", "Tentative"));
        Add("rank: no self attendee counts as accepted", personalThenWork, Copy("work", "w", null), Copy("personal", "p", "Accepted"));
        Add("rank: organiser by the organiser's own flag", personalThenWork,
            Copy("personal", "p", "Accepted"), new MergeInput("work", "w", "m", "meeting@example.com", true, null, false, "2026-11-06T10:00:00+01:00", "2026-11-06T11:00:00+01:00", null));
        Add("rank: organiser by the self attendee's flag only", personalThenWork,
            Copy("personal", "p", "Accepted"), new MergeInput("work", "w", "m", "meeting@example.com", false, "Declined", true, "2026-11-06T10:00:00+01:00", "2026-11-06T11:00:00+01:00", null));
        Add("rank: no organiser at all", personalThenWork,
            new MergeInput("personal", "p", "m", "meeting@example.com", null, "Tentative", false, "2026-11-06T10:00:00+01:00", "2026-11-06T11:00:00+01:00", null),
            new MergeInput("work", "w", "m", "meeting@example.com", null, "Accepted", false, "2026-11-06T10:00:00+01:00", "2026-11-06T11:00:00+01:00", null));
        string[] sevenAccounts = ["a", "b", "c", "d", "e", "f", "g"];
        Add("rank: seven copies, worst first", sevenAccounts,
            Copy("a", "a", "Declined"), Copy("b", "b", "NeedsAction"), Copy("c", "c", "Tentative"), Copy("d", "d", null),
            Copy("e", "e", "Accepted"), new MergeInput("f", "f", "m", "meeting@example.com", false, "Accepted", true, "2026-11-06T10:00:00+01:00", "2026-11-06T11:00:00+01:00", null),
            Copy("g", "g", "Declined", organizer: true));
        Add("rank: equal copies on one account keep their order", personalThenWork,
            Copy("work", "w1", "Accepted"), Copy("work", "w2", "Accepted"), Copy("work", "w3", "Accepted"));
        Add("rank: an unknown account comes after the known ones", personalThenWork,
            Copy("other", "o", "Accepted"), Copy("work", "w", "Accepted"), Copy("another", "a", "Accepted"));

        // What counts as the same meeting.
        Add("uid: the same instant written with another offset", personalThenWork,
            Copy("personal", "p", "Accepted", start: "2026-11-06T09:00:00Z", end: "2026-11-06T10:00:00Z"), Copy("work", "w", "Accepted"));
        Add("uid: a moved copy matches by its original start", personalThenWork,
            Copy("personal", "p", "Accepted", start: "2026-11-06T12:00:00+01:00", end: "2026-11-06T13:00:00+01:00", originalStart: "2026-11-06T10:00:00+01:00"),
            Copy("work", "w", "Accepted"));
        Add("uid: a copy moved to another copy's time doesn't match it", personalThenWork,
            Copy("personal", "p", "Accepted", originalStart: "2026-11-06T09:00:00+01:00"), Copy("work", "w", "Accepted"));
        Add("uid: different times stay apart", personalThenWork,
            Copy("personal", "p", "Accepted"), Copy("work", "w", "Accepted", start: "2026-11-06T10:30:00+01:00", end: "2026-11-06T11:30:00+01:00"));
        Add("uid: compared with case", personalThenWork, Copy("personal", "p", "Accepted", uid: "Meeting@example.com"), Copy("work", "w", "Accepted"));
        Add("uid: all-day copies", personalThenWork,
            Copy("personal", "p", "Accepted", start: "2026-11-06", end: "2026-11-07"), Copy("work", "w", "Accepted", start: "2026-11-06", end: "2026-11-07"));
        Add("uid: all-day and timed at midnight UTC stay apart", personalThenWork,
            Copy("personal", "p", "Accepted", start: "2026-11-06", end: "2026-11-07"), Copy("work", "w", "Accepted", start: "2026-11-06T00:00:00Z", end: "2026-11-07T00:00:00Z"));
        Add("no uid: the same event twice on one calendar merges", personalThenWork,
            Copy("work", "w", "Accepted", uid: null), Copy("work", "w", "Tentative", uid: null));
        Add("no uid: empty and missing uids count the same", personalThenWork,
            Copy("work", "w", "Accepted", uid: ""), Copy("work", "w", "Accepted", uid: null));
        Add("no uid: the same event ID on two calendars stays apart", personalThenWork,
            Copy("work", "w", "Accepted", uid: null), Copy("work", "w2", "Accepted", uid: null));
        // Each part of the key without a UID on its own: account, event ID and start.
        Add("no uid: the same calendar and event ID on two accounts stays apart", personalThenWork,
            Copy("personal", "w", "Accepted", uid: null), Copy("work", "w", "Accepted", uid: null));
        Add("no uid: two event IDs on one calendar at one start stay apart", personalThenWork,
            new MergeInput("work", "w", "m1", null, null, "Accepted", false, "2026-11-06T10:00:00+01:00", "2026-11-06T11:00:00+01:00", null),
            new MergeInput("work", "w", "m2", null, null, "Accepted", false, "2026-11-06T10:00:00+01:00", "2026-11-06T11:00:00+01:00", null));
        Add("no uid: one event ID at two starts stays apart", personalThenWork,
            Copy("work", "w", "Accepted", uid: null), Copy("work", "w", "Accepted", uid: null, start: "2026-11-06T12:00:00+01:00", end: "2026-11-06T13:00:00+01:00"));
        Add("no uid: compared by start, not original start", personalThenWork,
            Copy("work", "w", "Accepted", uid: null, originalStart: "2026-11-06T09:00:00+01:00"), Copy("work", "w", "Accepted", uid: null));
        Add("groups in the order they first appear", personalThenWork,
            Copy("work", "w", "Accepted", uid: "x@example.com"), Copy("work", "w", "Accepted", uid: "y@example.com"),
            Copy("personal", "p", "Accepted", uid: "x@example.com"), Copy("work", "w", "Accepted", uid: "z@example.com"),
            Copy("personal", "p", "Accepted", uid: "y@example.com"));
        Add("none", personalThenWork);
        return cases;
    }

    private static EventOccurrence ToOccurrence(MergeInput m)
    {
        var e = new CalendarEvent
        {
            Key = new EventKey(m.Account, m.Calendar, m.Id),
            ICalUid = m.Uid,
            Summary = m.Id,
            Start = Time(m.Start, null),
            End = Time(m.End, null),
            Organizer = m.OrganizerIsSelf is { } isSelf ? new EventPerson("organiser@example.com", null, isSelf) : null,
            Attendees = m.SelfResponse is { } response
                ? [new Attendee($"{m.Account}@example.com", null, Enum.Parse<AttendeeResponse>(response), true, m.SelfIsOrganizer, false, false, null)]
                : [],
        };
        return new EventOccurrence(e, e.Start, e.End, m.OriginalStart is null ? null : Time(m.OriginalStart, null));
    }

    private static List<WorldClockCase> WorldClockCases()
    {
        var cases = new List<WorldClockCase>();
        void Add(string name, string now, string zone, string home)
        {
            var (z, h, moment) = (Zone(zone), Zone(home), At(now));
            var reading = WorldClock.Read(moment, z, h);
            cases.Add(new WorldClockCase(
                name, now, zone, home, WallText(reading.Time), OffsetText(reading.Difference), reading.DayOffset,
                [InstantOffset(zone, z, moment), InstantOffset(home, h, moment)]));
        }

        // The C# tests' own readings (WorldClockTests).
        Add("test: New York from Warsaw at 03:30", "2026-11-06T03:30:00+01:00", NewYork, Warsaw);
        Add("test: Tokyo from Warsaw at 03:30", "2026-11-06T03:30:00+01:00", "Asia/Tokyo", Warsaw);
        Add("test: New York from Warsaw on 20 March", "2026-03-20T12:00:00+01:00", NewYork, Warsaw);
        Add("test: New York from Warsaw on 20 April", "2026-04-20T12:00:00+02:00", NewYork, Warsaw);
        Add("test: Kolkata from Warsaw", "2026-11-06T12:00:00+01:00", "Asia/Kolkata", Warsaw);

        // Clock changes on one side only.
        Add("New York from Warsaw before the US spring change", "2026-03-07T12:00:00Z", NewYork, Warsaw);
        Add("New York from Warsaw between the spring changes", "2026-03-09T12:00:00Z", NewYork, Warsaw);
        Add("New York from Warsaw after both spring changes", "2026-03-30T12:00:00Z", NewYork, Warsaw);
        Add("New York from Warsaw between the autumn changes", "2026-10-26T12:00:00Z", NewYork, Warsaw);
        Add("New York from Warsaw after both autumn changes", "2026-11-02T12:00:00Z", NewYork, Warsaw);
        Add("Sydney from Warsaw in January", "2026-01-15T12:00:00Z", "Australia/Sydney", Warsaw);
        Add("Sydney from Warsaw in July", "2026-07-15T12:00:00Z", "Australia/Sydney", Warsaw);

        // Odd offsets and days apart.
        Add("Kathmandu from Kolkata", "2026-11-06T12:00:00Z", "Asia/Kathmandu", "Asia/Kolkata");
        Add("Kolkata from Kathmandu", "2026-11-06T12:00:00Z", "Asia/Kolkata", "Asia/Kathmandu");
        Add("Auckland from Honolulu", "2026-01-15T12:00:00Z", "Pacific/Auckland", "Pacific/Honolulu");
        Add("Honolulu from Auckland", "2026-01-15T12:00:00Z", "Pacific/Honolulu", "Pacific/Auckland");
        Add("26 hours ahead, two days on the calendar", "2026-11-06T11:00:00Z", "Etc/GMT-14", "Etc/GMT+12");
        Add("26 hours behind", "2026-11-06T11:00:00Z", "Etc/GMT+12", "Etc/GMT-14");
        Add("the same zone", "2026-11-06T12:00:00Z", Warsaw, Warsaw);
        Add("UTC from Warsaw", "2026-11-06T12:00:00Z", "Etc/UTC", Warsaw);
        Add("Warsaw from UTC a second before its midnight", "2026-11-06T22:59:59Z", Warsaw, "Etc/UTC");
        Add("Warsaw from UTC at its midnight", "2026-11-06T23:00:00Z", Warsaw, "Etc/UTC");
        Add("New York from UTC after UTC's midnight", "2026-11-07T00:30:00Z", NewYork, "Etc/UTC");

        // Older history: Windows keeps the rule of today, IANA the rule of the time.
        Add("older history: Warsaw in June 1990", "1990-06-01T12:00:00Z", Warsaw, "Etc/UTC");
        Add("older history: Warsaw in October 1990", "1990-10-15T12:00:00Z", Warsaw, "Etc/UTC");

        // The ends of the range: .NET clamps to its first moment, with no offset.
        Add("range: year 1, behind UTC", "0001-01-01T02:00:00Z", "Etc/GMT+5", "Etc/UTC");
        Add("range: year 1, both behind UTC", "0001-01-01T02:00:00Z", "Etc/GMT+5", "Etc/GMT+12");
        Add("range: year 1, home behind UTC", "0001-01-01T02:00:00Z", "Etc/GMT-9", "Etc/GMT+5");
        Add("range: near jiff's last moment", "9999-12-30T21:00:00Z", "Etc/GMT-14", "Etc/GMT+12");
        return cases;
    }

    private static List<ZoneSweepCase> ZoneSweepCases()
    {
        var (from, to) = (new DateTimeOffset(2020, 1, 1, 0, 0, 0, TimeSpan.Zero), new DateTimeOffset(2031, 1, 1, 0, 0, 0, TimeSpan.Zero));
        var utc = Zone("Etc/UTC");
        var cases = new List<ZoneSweepCase>();
        foreach (string zone in CityZones())
        {
            var tz = Zone(zone);
            var changes = Changes(tz, from, to);
            var moments = new SortedSet<DateTimeOffset>();
            foreach (int year in new[] { 2010, 2026, 2030 })
            {
                moments.Add(new DateTimeOffset(year, 1, 15, 12, 0, 0, TimeSpan.Zero));
                moments.Add(new DateTimeOffset(year, 7, 15, 12, 0, 0, TimeSpan.Zero));
            }

            foreach (var (instant, _) in changes)
            {
                moments.Add(instant.AddSeconds(-1));
                moments.Add(instant);
            }

            var readings = moments.Select(m =>
            {
                var reading = WorldClock.Read(m, tz, utc);
                return $"{UtcText(m)} {WallText(reading.Time)} {OffsetText(reading.Difference)} {reading.DayOffset}";
            }).ToList();
            cases.Add(new ZoneSweepCase(
                zone, UtcText(from), UtcText(to), OffsetText(tz.GetUtcOffset(from)),
                changes.Select(c => $"{UtcText(c.Instant)} {OffsetText(c.Offset)}").ToList(), readings));
        }

        return cases;
    }

    private static List<ClockTextCase> ClockTextCases()
    {
        var cases = new List<ClockTextCase>();
        TimeSpan[] differences =
        [
            TimeSpan.Zero, TimeSpan.FromTicks(1), TimeSpan.FromSeconds(1), TimeSpan.FromSeconds(30), TimeSpan.FromSeconds(59),
            TimeSpan.FromMinutes(1), TimeSpan.FromMinutes(15), TimeSpan.FromMinutes(30), TimeSpan.FromHours(1),
            new TimeSpan(5, 30, 0), new TimeSpan(5, 45, 0), new TimeSpan(4, 56, 2), new TimeSpan(9, 0, 59),
            TimeSpan.FromHours(6), TimeSpan.FromHours(8), TimeSpan.FromHours(12), TimeSpan.FromHours(13),
            TimeSpan.FromHours(23), TimeSpan.FromHours(26), new TimeSpan(1, 2, 3, 0), TimeSpan.FromHours(100),
        ];
        foreach (var difference in differences)
        {
            cases.Add(new ClockTextCase(difference.Ticks, null, WorldClock.FormatDifference(difference)));
            if (difference != TimeSpan.Zero)
            {
                cases.Add(new ClockTextCase(-difference.Ticks, null, WorldClock.FormatDifference(-difference)));
            }
        }

        foreach (int day in new[] { int.MinValue, -2, -1, 0, 1, 2, int.MaxValue })
        {
            cases.Add(new ClockTextCase(null, day, WorldClock.FormatDay(day)));
        }

        return cases;
    }

    private static List<CitySearchCase> CitySearchCases()
    {
        (string Query, int Limit)[] queries =
        [
            // The C# test's own queries (WorldClockTests.Cities_are_found_by_the_start_of_their_name_or_country).
            ("new y", 12), ("san", 12), ("krakow", 12), ("japan", 12), ("york", 12),
            // Accents, letters with strokes, more than the limit, and words in any order.
            ("poland", 12), ("lodz", 12), ("Łódź", 12), ("sao", 12), ("são", 12), ("reykjavik", 12), ("bogota", 12),
            ("gdansk", 12), ("wroclaw", 12), ("İstanbul", 12), ("ISTANBUL", 12), ("türkiye", 12), ("turkiye", 12),
            ("united", 12), ("united", 3), ("united", 50), ("united kingdom", 12), ("kingdom united", 12),
            ("new york", 12), ("york new", 12), ("south", 12), ("st", 12), ("a", 12), ("ho chi", 12), ("UTC", 12),
            ("coordinated", 12), ("kyiv", 12), ("zurich", 12), ("cape", 12), ("zz", 12), ("", 12), ("   ", 12),
        ];
        return queries.Select(q => new CitySearchCase(q.Query, q.Limit, Cities.Find(q.Query, q.Limit).Select(c => c.Name).ToList())).ToList();
    }

    /// <summary>Every offset change of <paramref name="zone"/> in [from, to), found hour by hour and narrowed to the second.</summary>
    private static List<(DateTimeOffset Instant, TimeSpan Offset)> Changes(TimeZoneInfo zone, DateTimeOffset from, DateTimeOffset to)
    {
        var changes = new List<(DateTimeOffset, TimeSpan)>();
        var offset = zone.GetUtcOffset(from);
        for (var hour = from; hour < to; hour = hour.AddHours(1))
        {
            var next = hour.AddHours(1);
            var nextOffset = zone.GetUtcOffset(next);
            if (nextOffset == offset)
            {
                continue;
            }

            long low = hour.ToUnixTimeSeconds(), high = next.ToUnixTimeSeconds();
            while (high - low > 1)
            {
                long middle = low + (high - low) / 2;
                if (zone.GetUtcOffset(DateTimeOffset.FromUnixTimeSeconds(middle)) == offset)
                {
                    low = middle;
                }
                else
                {
                    high = middle;
                }
            }

            changes.Add((DateTimeOffset.FromUnixTimeSeconds(high), nextOffset));
            offset = nextOffset;
        }

        return changes;
    }

    /// <summary>The distinct time zones of the world clock's cities, in the order the list first names them.</summary>
    private static IEnumerable<string> CityZones() => Cities.All.Select(c => c.ZoneId).Distinct();

    private static TimeZoneInfo Zone(string id) => TimeZoneInfo.FindSystemTimeZoneById(id);

    /// <summary>"Europe/Warsaw 2026-11-06T15:00:00Z +01:00:00": the zone's offset at an instant.</summary>
    private static string InstantOffset(string id, TimeZoneInfo zone, DateTimeOffset moment) =>
        $"{id} {UtcText(moment)} {OffsetText(zone.GetUtcOffset(moment))}";

    /// <summary>
    /// "Europe/Warsaw 2026-11-06T00:00:00 +01:00:00": the offset .NET gives a wall-clock time in the zone (standard time
    /// where it happens twice), or "skipped" where it doesn't happen.
    /// </summary>
    private static string WallOffset(string id, TimeZoneInfo zone, DateTime local) =>
        $"{id} {WallText(local)} {(zone.IsInvalidTime(local) ? "skipped" : OffsetText(zone.GetUtcOffset(local)))}";

    /// <summary>"+01:00:00", "-04:56:02", "+26:00:00": a UTC offset or a difference between two.</summary>
    private static string OffsetText(TimeSpan offset)
    {
        var size = offset.Duration();
        return $"{(offset < TimeSpan.Zero ? "-" : "+")}{(long)size.TotalHours:00}:{size.Minutes:00}:{size.Seconds:00}";
    }

    private static string UtcText(DateTimeOffset moment) =>
        moment.UtcDateTime.ToString("yyyy-MM-dd'T'HH:mm:ss.FFFFFFF'Z'", CultureInfo.InvariantCulture);

    /// <summary>A wall-clock time; fractions of a second only where there are some.</summary>
    private static string WallText(DateTime time) =>
        time.ToString("yyyy-MM-dd'T'HH:mm:ss.FFFFFFF", CultureInfo.InvariantCulture);

    /// <summary>The day <paramref name="days"/> away, or null past .NET's range.</summary>
    private static DateOnly? AddDays(DateOnly day, int days) =>
        day.DayNumber + days is var n && n >= DateOnly.MinValue.DayNumber && n <= DateOnly.MaxValue.DayNumber
            ? DateOnly.FromDayNumber(n)
            : null;

    /// <summary>The time <paramref name="by"/> away, or null past .NET's range.</summary>
    private static DateTime? Shift(DateTime time, TimeSpan by) =>
        time.Ticks + by.Ticks is var ticks && ticks >= DateTime.MinValue.Ticks && ticks <= DateTime.MaxValue.Ticks
            ? new DateTime(ticks)
            : null;

    private static string Round(double value) => value.ToString("R", CultureInfo.InvariantCulture);
}

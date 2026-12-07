// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

using System.Net;
using System.Reflection;
using System.Text;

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
        Add("no-break space before", "&# 65;");
        Add("ideographic space before", "&#　65;");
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
}

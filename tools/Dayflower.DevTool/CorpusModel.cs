// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

/// <summary>Golden files for the model: how C# compares text ignoring case (CalendarEvent.CanDelete uses it).</summary>
internal static partial class Corpus
{
    private sealed record CasingCase(string A, string B, bool EqualIgnoringCase);

    /// <summary>A code point that ToUpperInvariant or ToLowerInvariant changes, and what each makes of it.</summary>
    private sealed record InvariantCasingCase(int CodePoint, string Upper, string Lower);

    /// <summary>
    /// Every code point that .NET's ToUpperInvariant or ToLowerInvariant changes (the rest stay as they are), for
    /// Core's own copy of the two (editing reads rule parts upper-cased, meeting links lower-case hosts).
    /// </summary>
    private static void RecordInvariantCasing(string folder)
    {
        var cases = new List<InvariantCasingCase>();
        for (int codePoint = 0; codePoint <= 0x10FFFF; codePoint++)
        {
            if (codePoint is >= 0xD800 and <= 0xDFFF)
            {
                continue;
            }

            string text = char.ConvertFromUtf32(codePoint);
            string upper = text.ToUpperInvariant(), lower = text.ToLowerInvariant();
            if (upper != text || lower != text)
            {
                cases.Add(new InvariantCasingCase(codePoint, upper, lower));
            }
        }

        Write(folder, "casing-invariant", cases);
    }

    private static void RecordModel(string folder)
    {
        (string, string)[] pairs =
        [
            ("Team@Example.com", "team@example.COM"),
            ("primary", "PRIMARY"),
            ("zażółć gęślą jaźń", "ZAŻÓŁĆ GĘŚLĄ JAŹŃ"),
            ("straße", "STRASSE"),
            ("straße", "STRAẞE"),
            ("İstanbul", "istanbul"),
            ("ıi", "II"),
            ("Σίσυφος", "ΣΊΣΥΦΟΣ"),
            ("ς", "Σ"),
            ("µ", "Μ"),
            ("K", "k"),
            ("K", "K"),
            ("ǅ", "ǆ"),
            ("ǅ", "Ǆ"),
            ("ſ", "s"),
            ("ﬀ", "FF"),
            ("Привет", "ПРИВЕТ"),
            ("Ǉ", "ǉ"),
            ("\U00010428", "\U00010400"),
            ("a", "ab"),
            ("", ""),
        ];
        Write(folder, "casing", pairs
            .Select(p => new CasingCase(p.Item1, p.Item2, string.Equals(p.Item1, p.Item2, StringComparison.OrdinalIgnoreCase)))
            .ToList());
    }
}

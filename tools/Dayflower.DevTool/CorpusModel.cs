// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

/// <summary>Golden files for the model: how C# compares text ignoring case (CalendarEvent.CanDelete uses it).</summary>
internal static partial class Corpus
{
    private sealed record CasingCase(string A, string B, bool EqualIgnoringCase);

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

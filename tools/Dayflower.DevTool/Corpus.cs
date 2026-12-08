// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

using System.Globalization;
using System.Reflection;
using System.Text;
using System.Text.Encodings.Web;
using System.Text.Json;
using System.Text.Json.Serialization;
using Dayflower.Core.Model;

/// <summary>
/// Records the golden files of the Rust port (docs/RUST-PORT.md, section 3): made-up inputs and what the C# Core
/// returns for them, as JSON in tests/corpus, read by the Rust tests. Only invented events go in: the repo is public.
/// The output depends on nothing but the inputs here and, for day and month names, this machine's culture data, so
/// recording twice on one machine gives the same files.
/// </summary>
/// <remarks>
/// Each module's cases live in their own file (Corpus&lt;Module&gt;.cs) with one <c>private static void
/// Record&lt;Module&gt;(string folder)</c>, found here by name, so modules can be added without touching this file.
/// </remarks>
internal static partial class Corpus
{
    /// <summary>Cases with more occurrences than this keep only their count, first and last.</summary>
    private const int MaxListed = 60;

    private static readonly JsonSerializerOptions Json = new()
    {
        WriteIndented = true,
        IndentSize = 2,
        NewLine = "\n",
        PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower,
        Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
    };

    public static int Record(string folder)
    {
        CultureInfo.CurrentCulture = CultureInfo.InvariantCulture;
        CultureInfo.CurrentUICulture = CultureInfo.InvariantCulture;
        Directory.CreateDirectory(folder);
        var recorders = typeof(Corpus)
            .GetMethods(BindingFlags.NonPublic | BindingFlags.Static)
            .Where(m => m.Name.StartsWith("Record", StringComparison.Ordinal) && m.Name != nameof(Record)
                        && m.GetParameters() is [{ ParameterType: var type }] && type == typeof(string))
            .OrderBy(m => m.Name, StringComparer.Ordinal);
        foreach (var recorder in recorders)
        {
            recorder.Invoke(null, [folder]);
        }

        return 0;
    }

    private static void Write<T>(string folder, string name, IReadOnlyList<T> cases)
    {
        string path = Path.Combine(folder, name + ".json");
        File.WriteAllText(path, JsonSerializer.Serialize(new { cases }, Json) + "\n", new UTF8Encoding(false));
        Console.WriteLine($"{path}: {cases.Count} cases");
    }

    /// <summary>"2026-11-06" is a whole day; anything longer is a moment, in <paramref name="zone"/> when given.</summary>
    private static EventTime Time(string value, string? zone) => value.Length == 10
        ? EventTime.AllDay(DateOnly.ParseExact(value, "yyyy-MM-dd", CultureInfo.InvariantCulture))
        : EventTime.At(At(value), zone);

    private static DateTimeOffset At(string iso) => DateTimeOffset.Parse(iso, CultureInfo.InvariantCulture);
}

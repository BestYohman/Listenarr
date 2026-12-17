using System.Globalization;
using System.Text;
using System.Text.RegularExpressions;

namespace Listenarr.Application.Search.Matching;

/// <summary>
/// Other ways to write the title of a book that still name the same book, for comparing with release names.
/// Nothing that tells two books or two recordings apart is dropped.
/// </summary>
public static partial class ReferenceTitleVariants
{
    private const int MostTitles = 48;

    private static readonly string[] FullCastLabels =
        ["Full-Cast Edition", "Full-Cast", "Full-Cast Audio Edition", "Full-Cast Audio"];
    private static readonly string[] DramatizedLabels = ["Dramatized Adaptation", "Dramatised Adaptation"];

    public static IReadOnlyList<string> Expand(
        IReadOnlyList<string> titles,
        IReadOnlyList<ReleaseSeriesReference> series)
    {
        var names = titles.ToList();
        foreach (var title in titles)
        {
            AddIfNew(names, WithoutNote(Unabridged(), title));
            AddIfNew(names, WithoutBookNumber(title, series.Select(reference => reference.Position)));
            AddEditions(names, title, FullCast(), FullCastLabels);
            AddEditions(names, title, Dramatized(), DramatizedLabels);
        }

        foreach (var respell in new Func<string, string>[] { OtherAnd, WithoutCommas, WithoutAbbreviationDots, WithoutAccents })
        {
            foreach (var name in names.ToArray())
            {
                AddIfNew(names, respell(name));
            }
        }

        return names;
    }

    /// <summary>
    /// Takes ", Book 1" off a title when the series says that this is its first book. Release names give the number
    /// in their own way, or not at all.
    /// </summary>
    public static string WithoutBookNumber(string title, IEnumerable<string?> positions)
    {
        var match = BookNumber().Match(title);
        return match.Success
            && positions.Any(position => string.Equals(
                position?.Trim().TrimStart('0'), match.Groups["number"].Value.TrimStart('0'), StringComparison.Ordinal))
                ? title[..match.Index]
                : title;
    }

    private static string WithoutNote(Regex note, string title)
    {
        var without = note.Replace(title, string.Empty).Trim();
        return without.Length > 0 ? without : title;
    }

    private static void AddEditions(List<string> names, string title, Regex note, string[] labels)
    {
        var match = note.Match(title);
        if (!match.Success)
        {
            return;
        }

        foreach (var label in labels)
        {
            AddIfNew(names, $"{title[..match.Index]} ({label})");
            AddIfNew(names, $"{title[..match.Index]} [{label}]");
        }
    }

    private static string OtherAnd(string title) => title.Contains('&')
        ? title.Replace(" & ", " and ", StringComparison.Ordinal)
        : AndWord().Replace(title, " & ");

    private static string WithoutCommas(string title) => title.Replace(",", string.Empty, StringComparison.Ordinal);

    private static string WithoutAbbreviationDots(string title) => AbbreviationDot().Replace(title, string.Empty);

    private static string WithoutAccents(string title)
    {
        var plain = new StringBuilder(title.Length);
        foreach (var character in title.Normalize(NormalizationForm.FormD))
        {
            if (CharUnicodeInfo.GetUnicodeCategory(character) != UnicodeCategory.NonSpacingMark)
            {
                plain.Append(character);
            }
        }

        return plain.ToString().Normalize(NormalizationForm.FormC);
    }

    private static void AddIfNew(List<string> names, string name)
    {
        if (names.Count < MostTitles && name.Length > 0 && !names.Contains(name, StringComparer.OrdinalIgnoreCase))
        {
            names.Add(name);
        }
    }

    [GeneratedRegex(@"\s*[\(\[]\s*unabridged(?:\s+edition)?\s*[\)\]]\s*$", RegexOptions.IgnoreCase)]
    private static partial Regex Unabridged();

    [GeneratedRegex(@"\s*[\(\[]\s*full[ -]cast(?:\s+audio)?(?:\s+edition)?\s*[\)\]]\s*$", RegexOptions.IgnoreCase)]
    private static partial Regex FullCast();

    [GeneratedRegex(@"\s*[\(\[]\s*dramati[sz]ed(?:\s+adaptation)?\s*[\)\]]\s*$", RegexOptions.IgnoreCase)]
    private static partial Regex Dramatized();

    [GeneratedRegex(@"(?:\s*,\s*|\s+\(|\s+)book\s+(?<number>\d{1,3})\)?\s*$", RegexOptions.IgnoreCase)]
    private static partial Regex BookNumber();

    [GeneratedRegex(@"\s+and\s+", RegexOptions.IgnoreCase)]
    private static partial Regex AndWord();

    [GeneratedRegex(@"(?<=\b(?:Mr|Mrs|Ms|Dr|St|Jr|Sr|Vol|No))\.", RegexOptions.IgnoreCase)]
    private static partial Regex AbbreviationDot();
}

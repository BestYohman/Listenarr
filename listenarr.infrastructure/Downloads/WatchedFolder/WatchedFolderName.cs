/*
 * Listenarr - Audiobook Management System
 * Copyright (C) 2024-2026 Listenarr Contributors
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published
 * by the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
 * GNU Affero General Public License for more details.
 *
 * You should have received a copy of the GNU Affero General Public License
 * along with this program. If not, see <https://www.gnu.org/licenses/>.
 */

using System.Globalization;
using System.Text.RegularExpressions;

namespace Listenarr.Infrastructure.Downloads.WatchedFolder;

/// <summary>
/// Reads names of the form "Author - Title" or "Author - Series 05 - Title", with the marks that people who share
/// books add to them. The author and the whole title must be the same as the book's.
/// </summary>
internal static partial class WatchedFolderName
{
    public static bool IsExactly(string name, Audiobook book)
    {
        var text = name.Replace(" ~ ", " - ", StringComparison.Ordinal);
        for (var shorter = TrailingMark().Replace(text, string.Empty); shorter != text;
            shorter = TrailingMark().Replace(text, string.Empty))
        {
            text = shorter;
        }

        var parts = text.Split(" - ", StringSplitOptions.TrimEntries | StringSplitOptions.RemoveEmptyEntries);
        if (parts.Length is < 2 or > 3)
        {
            return false;
        }

        var author = Letters(parts[0]);
        var title = Letters(SeriesCode().Replace(parts[^1], string.Empty));
        return title.Length > 0
            && (book.Authors ?? []).Any(name => Letters(name) == author)
            && Titles(book.Title).Any(candidate => Letters(candidate) == title)
            && (parts.Length == 2 || !IsAnotherPosition(parts[1], book.SeriesNumber));
    }

    /// <summary>What the names of a book's files have in common, without the track or part number.</summary>
    public static string? SharedBy(IReadOnlyList<string> files)
    {
        if (files.Count < 2)
        {
            return null;
        }

        var names = files.Select(Path.GetFileNameWithoutExtension).OfType<string>().ToList();
        var length = names.Min(name => name.Length);
        var shared = 0;
        while (shared < length && names.All(name => name[shared] == names[0][shared]))
        {
            shared++;
        }

        var text = TrailingNumber().Replace(names[0][..shared], string.Empty).Trim();
        return text.Count(char.IsLetter) < 4 ? null : text;
    }

    // Some stores put the series behind the title: "The Preditorial Page: Avery Shaw Mystery Book 5".
    private static IEnumerable<string> Titles(string? title)
    {
        var text = title ?? string.Empty;
        yield return text;
        var colon = text.IndexOf(':', StringComparison.Ordinal);
        if (colon > 0 && BookNumber().IsMatch(text[colon..]))
        {
            yield return text[..colon];
        }
    }

    private static bool IsAnotherPosition(string series, string? expected)
    {
        var found = LastNumber().Match(series);
        return found.Success
            && decimal.TryParse(expected, NumberStyles.AllowDecimalPoint, CultureInfo.InvariantCulture, out var position)
            && decimal.Parse(found.Value, NumberStyles.AllowDecimalPoint, CultureInfo.InvariantCulture) != position;
    }

    private static string Letters(string? text) =>
        string.Concat((text ?? string.Empty).Where(char.IsLetterOrDigit)).ToUpperInvariant();

    // A year, or a ripper's own code such as (u457~39-64.44-js-chap). Anything else may matter, such as (Abridged).
    [GeneratedRegex(@"\s*\((?:(?:19|20)\d{2}|[^()]*~[^()]*)\)\s*$")]
    private static partial Regex TrailingMark();

    // The series' initials and number: "LK06 Stolen".
    [GeneratedRegex(@"^[A-Z]{1,4}\d{1,3}\s+(?=\S)")]
    private static partial Regex SeriesCode();

    [GeneratedRegex(@"[\s._,(\[#-]*(?:\b(?:cd|dis[ck]|part|pt|chapter|track)[\s._-]*)?\d*$", RegexOptions.IgnoreCase)]
    private static partial Regex TrailingNumber();

    [GeneratedRegex(@"\bbook\s+\d", RegexOptions.IgnoreCase)]
    private static partial Regex BookNumber();

    [GeneratedRegex(@"\d+(?:\.\d+)?(?=\D*$)")]
    private static partial Regex LastNumber();
}

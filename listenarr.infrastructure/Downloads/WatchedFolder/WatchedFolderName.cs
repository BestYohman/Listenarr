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
    /// <summary>A way to read a name: who wrote it, what it is called, and its place in a series.</summary>
    internal sealed record Reading(string Author, string Title, string? Series);

    public static bool IsExactly(string name, Audiobook book) => Readings(name).Any(reading =>
        IsAuthorOf(reading.Author, book)
        && Letters(reading.Title) is { Length: > 0 } title
        && Titles(book).Any(candidate => Letters(candidate) == title)
        && (reading.Series == null || !IsAnotherPosition(reading.Series, book.SeriesNumber)));

    /// <summary>Every way to read a name, the usual one first. A name without an author gives none.</summary>
    public static IReadOnlyList<Reading> Readings(string name)
    {
        var text = name.Replace(" ~ ", " - ", StringComparison.Ordinal);
        for (var shorter = TrailingMark().Replace(text, string.Empty); shorter != text;
            shorter = TrailingMark().Replace(text, string.Empty))
        {
            text = shorter;
        }

        var parts = text.Split(" - ", StringSplitOptions.TrimEntries | StringSplitOptions.RemoveEmptyEntries);
        var last = parts.Length == 0 ? string.Empty : SeriesCode().Replace(parts[^1], string.Empty);
        var written = parts.Length == 1 ? TitleByAuthor().Match(parts[0]) : Match.Empty;
        return parts.Length switch
        {
            1 when written.Success => [new(written.Groups["author"].Value, written.Groups["title"].Value, null)],
            2 => [new(parts[0], last, null), new(parts[1], parts[0], null)],
            3 => [new(parts[0], last, parts[1]), new(parts[0], $"{parts[1]} {parts[2]}", null)],
            4 => [new(parts[0], last, $"{parts[1]} {parts[2]}")],
            _ => []
        };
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
    private static IEnumerable<string> Titles(Audiobook book)
    {
        var text = book.Title ?? string.Empty;
        yield return text;
        yield return $"{text} {book.Subtitle}";
        var colon = text.IndexOf(':', StringComparison.Ordinal);
        if (colon > 0 && BookNumber().IsMatch(text[colon..]))
        {
            yield return text[..colon];
        }
    }

    /// <summary>The same name, or for one of several authors the same first and last name.</summary>
    private static bool IsAuthorOf(string name, Audiobook book) =>
        new[] { name }.Concat(BetweenAuthors().Split(name)).Any(written => (book.Authors ?? []).Any(author =>
            Letters(written) is { Length: > 0 } letters && letters == Letters(author)
            || FirstAndLast(written) is { } person && person == FirstAndLast(author)));

    private static (string First, string Last)? FirstAndLast(string? name)
    {
        var words = (name ?? string.Empty).Split([' ', '.', ','], StringSplitOptions.RemoveEmptyEntries)
            .Select(Letters)
            .Where(word => word.Length > 0 && word is not ("JR" or "SR" or "PHD" or "MD"))
            .ToList();
        // A lone initial is not enough to tell one person from another.
        return words.Count > 1 && words[0].Length > 1 ? (words[0], words[^1]) : null;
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

    // A year, the format, or a ripper's own code such as (u457~39-64.44-js-chap). Anything else may matter, such as
    // (Abridged).
    [GeneratedRegex(@"\s*(?:[(\[](?:(?:19|20)\d{2}|unabridged|audiobook|mp3|m4b|\d+\s*kbps|[^()\[\]]*~[^()\[\]]*)[)\]]|\bunabridged)\s*$", RegexOptions.IgnoreCase)]
    private static partial Regex TrailingMark();

    [GeneratedRegex(@"^(?<title>.+)\s+by\s+(?<author>\S.*)$", RegexOptions.IgnoreCase)]
    private static partial Regex TitleByAuthor();

    [GeneratedRegex(@"\s*[,;&]\s*|\s+and\s+", RegexOptions.IgnoreCase)]
    private static partial Regex BetweenAuthors();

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

/*
 * Listenarr - Audiobook Management System
 * Copyright (C) 2024-2026 Listenarr Contributors
 */
using System.Text.RegularExpressions;
using Listenarr.Domain.Common;

namespace Listenarr.Infrastructure.Library.Scanning
{
    /// <summary>Whether loose files belong to the same book.</summary>
    public partial class UnmatchedScanProcessor
    {
        private static string BookFolderOf(string folder, string libraryRoot, FileSystemPathSemantics semantics)
        {
            var book = DiscFolders.BookFolderOf(folder);
            return semantics.Comparer.Equals(Path.TrimEndingDirectorySeparator(book), Path.TrimEndingDirectorySeparator(libraryRoot))
                ? folder
                : book;
        }

        // Parts of one book carry the same title once the part number is gone. One title merely
        // containing the other means a sequel: "Dune" and "Dune Messiah".
        private static string TitleKeyOf(string? title)
        {
            var key = FileUtils.NormalizeComparisonValue(PartNumber().Replace(title ?? string.Empty, " "));
            // A shortened recording is another edition, not another part.
            return key.Length > 0 && Abridged().IsMatch(title!) ? key + "|abridged" : key;
        }

        /// <summary>
        /// A box set can have one folder per book that is named like a disc. Different ASINs show that, and
        /// then each folder is its own book.
        /// </summary>
        private static List<List<string>>? SplitBoxSet(
            IReadOnlyCollection<string> files,
            IReadOnlyDictionary<string, PathParsedMetadata> tags,
            FileSystemPathSemantics semantics)
        {
            var folders = files.GroupBy(file => Path.GetDirectoryName(file) ?? string.Empty, semantics.Comparer).ToList();
            var asins = folders.Select(folder => folder
                .Select(file => tags.TryGetValue(file, out var found) ? found.Asin : null)
                .FirstOrDefault(asin => !string.IsNullOrWhiteSpace(asin))).ToList();
            return asins.OfType<string>().Distinct(StringComparer.OrdinalIgnoreCase).Count() > 1
                && asins.All(asin => asin != null)
                && asins.Distinct(StringComparer.OrdinalIgnoreCase).Count() == folders.Count
                    ? [.. folders.Select(folder => folder.ToList())]
                    : null;
        }

        [GeneratedRegex(@"\babridged\b", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
        private static partial Regex Abridged();

        [GeneratedRegex(@"\b(?:(?:part|pt|disc|disk|cd|track|chapter)\s*[-_.#]?\s*\d+(?:\s*of\s*\d+)?|\d+\s*of\s*\d+|unabridged|abridged|audiobook)\b", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
        private static partial Regex PartNumber();

        private static bool TitlesAndAuthorsMatch(GroupCandidate left, GroupCandidate right)
        {
            if (!string.Equals(left.TitleKey, right.TitleKey, StringComparison.Ordinal)
                || !string.IsNullOrEmpty(left.Asin) && !string.IsNullOrEmpty(right.Asin)
                    && !string.Equals(left.Asin, right.Asin, StringComparison.OrdinalIgnoreCase))
            {
                return false;
            }

            return AuthorsCompatible(left.AuthorKey, right.AuthorKey);
        }

        private static bool AuthorsCompatible(string? leftAuthor, string? rightAuthor)
        {
            if (string.IsNullOrWhiteSpace(leftAuthor) || string.IsNullOrWhiteSpace(rightAuthor))
            {
                return true;
            }

            return FileUtils.ValuesOverlap(leftAuthor, rightAuthor);
        }
    }
}

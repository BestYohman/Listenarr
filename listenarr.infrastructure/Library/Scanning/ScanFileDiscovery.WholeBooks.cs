using System.Text.RegularExpressions;
using Listenarr.Domain.Common;

namespace Listenarr.Infrastructure.Library.Scanning;

internal static partial class ScanFileDiscovery
{
    /// <summary>
    /// Folders with a file that has exactly the book's title. That file is the whole book, so other titles
    /// beside it are other books, even in a folder of that name, such as a series named after its first book.
    /// </summary>
    private static HashSet<string> FindWholeBookFolders(
        IEnumerable<string> candidates,
        Audiobook audiobook,
        FileSystemPathSemantics semantics)
    {
        // Not the title with a series number: "Mistborn 1" is as likely the first of many parts.
        var names = new HashSet<string>(StringComparer.Ordinal);
        AddToken(names, audiobook.Title);
        AddToken(names, JoinMetadata(audiobook.Title, audiobook.Subtitle));
        return candidates
            .Where(candidate => FileNameMatchesExpectedTitle(candidate, names))
            .Select(candidate => Path.GetDirectoryName(candidate) ?? string.Empty)
            .ToHashSet(semantics.Comparer);
    }

    /// <summary>
    /// Whether a file's name is a title of its own. A part is not: "Dune 2", "Dune - Part 2", "02 - Dune",
    /// or a name without any title, such as "Chapter 3".
    /// </summary>
    private static bool HasAnotherTitle(string candidate, IReadOnlySet<string> titleTokens)
    {
        var name = NormalizeMetadataToken(Path.GetFileNameWithoutExtension(candidate));
        var withoutPartNumber = NormalizeMetadataToken(FileUtils.ExtractComparableAudioStem(candidate));
        return withoutPartNumber.Length > 0
            && !titleTokens.Contains(name)
            && !titleTokens.Contains(withoutPartNumber)
            && !titleTokens.Any(title => IsPartName(name, title) || IsPartName(withoutPartNumber, title));
    }

    private static bool IsPartName(string name, string title) =>
        name.StartsWith(title + " ", StringComparison.Ordinal)
        && Regex.IsMatch(name[(title.Length + 1)..], @"^(?:(?:part|pt|track|chapter|ch|disc|disk|cd|side)\b|\d)");
}

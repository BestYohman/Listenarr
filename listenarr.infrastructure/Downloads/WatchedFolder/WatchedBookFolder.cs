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

using System.Text.RegularExpressions;
using Listenarr.Domain.Common;

namespace Listenarr.Infrastructure.Downloads.WatchedFolder;

/// <summary>The audio of one book somewhere below the watched folder: a folder, or a file on its own.</summary>
/// <param name="Path">The folder or file to import.</param>
/// <param name="AudioFiles">Its audio files, in order.</param>
/// <param name="Size">The size of everything in it.</param>
/// <param name="Signature">Changes whenever a file is added, removed or written to.</param>
/// <param name="Names">What the book may be called, best first.</param>
internal sealed partial record WatchedBookFolder(
    string Path,
    IReadOnlyList<string> AudioFiles,
    long Size,
    string Signature,
    IReadOnlyList<string> Names)
{
    // SABnzbd unpacks into these, or leaves what it could not finish there.
    private static readonly string[] UnfinishedPrefixes = ["_UNPACK_", "_FAILED_", "__ADMIN__", "."];

    private static readonly EnumerationOptions EveryFile = new()
    {
        RecurseSubdirectories = true,
        IgnoreInaccessible = true,
        AttributesToSkip = FileAttributes.ReparsePoint | FileAttributes.System
    };

    /// <summary>
    /// The books below a folder. Files lying in <paramref name="root"/> itself could belong to anything, so they
    /// only count, each as a book, with <paramref name="looseFiles"/>.
    /// </summary>
    public static IReadOnlyList<WatchedBookFolder> Find(string root, bool looseFiles = false)
    {
        root = System.IO.Path.TrimEndingDirectorySeparator(System.IO.Path.GetFullPath(root));
        var folders = Directory.EnumerateFiles(root, "*", EveryFile)
            .Where(FileUtils.IsAudioFile)
            .Where(file => !IsUnfinished(System.IO.Path.GetRelativePath(root, file)))
            .Select(file => BookFolderOf(file, root) ?? (looseFiles ? file : null))
            .OfType<string>()
            .Distinct(StringComparer.Ordinal)
            .ToList();

        // A folder is imported with everything below it, so one inside another is not a book of its own.
        return [.. folders
            .Where(folder => !folders.Any(other => other.Length < folder.Length
                && folder.StartsWith(other + System.IO.Path.DirectorySeparatorChar, StringComparison.Ordinal)))
            .Order(StringComparer.OrdinalIgnoreCase)
            .Select(folder => Read(folder, root))];
    }

    /// <summary>
    /// A name as a release title: "Megan Miranda (2024) Daughter of Mine" is "Megan Miranda - Daughter of Mine (2024)".
    /// </summary>
    internal static string AsReleaseTitle(string name)
    {
        var text = name.Replace('_', ' ').Trim();
        var match = AuthorYearTitle().Match(text);
        return match.Success && !match.Groups["author"].Value.Contains(" - ", StringComparison.Ordinal)
            ? $"{match.Groups["author"].Value.Trim()} - {match.Groups["title"].Value.Trim()} ({match.Groups["year"].Value})"
            : text;
    }

    private static WatchedBookFolder Read(string folder, string root)
    {
        var isFile = File.Exists(folder);
        var files = (isFile ? [new FileInfo(folder)] : new DirectoryInfo(folder).EnumerateFiles("*", EveryFile))
            .OrderBy(file => file.FullName, StringComparer.OrdinalIgnoreCase)
            .ToList();
        var audio = files.Where(file => FileUtils.IsAudioFile(file.FullName)).Select(file => file.FullName).ToList();
        var size = files.Sum(file => file.Length);
        var newest = files.Count == 0 ? 0 : files.Max(file => file.LastWriteTimeUtc.Ticks);

        // The download's own folder is often a scrambled name, with the real one inside it.
        List<string> names = [isFile ? System.IO.Path.GetFileNameWithoutExtension(folder) : System.IO.Path.GetFileName(folder)];
        if (audio.Count == 1)
        {
            names.Add(System.IO.Path.GetFileNameWithoutExtension(audio[0]));
        }

        if (WatchedFolderName.SharedBy(audio) is { } shared)
        {
            names.Add(shared);
        }

        if (System.IO.Path.GetDirectoryName(folder) is { } parent && !string.Equals(parent, root, StringComparison.Ordinal))
        {
            names.Add(System.IO.Path.GetFileName(parent));

            // Kept as in a library: Author/Title, or Author/Series/Title.
            for (var above = parent; above != null && above.Length > root.Length; above = System.IO.Path.GetDirectoryName(above))
            {
                names.Add($"{System.IO.Path.GetFileName(above)} - {names[0]}");
            }
        }

        return new WatchedBookFolder(
            folder,
            audio,
            size,
            $"{files.Count}|{size}|{newest}",
            [.. names.SelectMany(name => new[] { AsReleaseTitle(name), name.Replace('_', ' ').Trim() }).Where(name => name.Length > 0).Distinct(StringComparer.OrdinalIgnoreCase)]);
    }

    private static string? BookFolderOf(string file, string root)
    {
        var folder = System.IO.Path.GetDirectoryName(file);
        while (folder != null && folder.Length > root.Length && Disc().IsMatch(System.IO.Path.GetFileName(folder)))
        {
            folder = System.IO.Path.GetDirectoryName(folder);
        }

        return folder == null || folder.Length <= root.Length ? null : folder;
    }

    private static bool IsUnfinished(string relativePath) =>
        relativePath.Split(System.IO.Path.DirectorySeparatorChar).Any(part =>
            UnfinishedPrefixes.Any(prefix => part.StartsWith(prefix, StringComparison.OrdinalIgnoreCase)));

    [GeneratedRegex(@"^(?:cd|dis[ck]|part|side)[\s._-]*\d{1,3}$", RegexOptions.IgnoreCase)]
    private static partial Regex Disc();

    [GeneratedRegex(@"^(?<author>[^()\[\]]{2,120}?)\s*\((?<year>(?:19|20)\d{2})\)[\s-]*(?<title>[^\s-].*)$")]
    private static partial Regex AuthorYearTitle();
}

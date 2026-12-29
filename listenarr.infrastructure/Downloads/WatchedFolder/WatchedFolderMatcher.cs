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

namespace Listenarr.Infrastructure.Downloads.WatchedFolder;

/// <summary>Finds the book a folder holds, with the same strict title and author check as an automatic search.</summary>
internal sealed class WatchedFolderMatcher(
    IAutomaticSearchScoringService scoring,
    IMetadataService metadata,
    IReadOnlyList<Audiobook> books)
{
    /// <summary>Every book that fits. Only a single one is safe to import.</summary>
    public async Task<IReadOnlyList<Audiobook>> FindAsync(WatchedBookFolder folder, CancellationToken cancellationToken)
    {
        foreach (var name in folder.Names)
        {
            if (await FitAsync(name, cancellationToken) is { Count: > 0 } found)
            {
                return found;
            }
        }

        // The names say nothing, so ask the tags of the first file.
        var tags = await metadata.ExtractFileMetadataAsync(folder.AudioFiles[0]);
        var author = string.IsNullOrWhiteSpace(tags?.AlbumArtist) ? tags?.Artist : tags.AlbumArtist;
        if (string.IsNullOrWhiteSpace(author))
        {
            return [];
        }

        foreach (var title in new[] { tags!.Album, tags.Title }.Where(title => !string.IsNullOrWhiteSpace(title)))
        {
            if (await FitAsync($"{author} - {title}", cancellationToken) is { Count: > 0 } found)
            {
                return found;
            }
        }

        return [];
    }

    private async Task<List<Audiobook>> FitAsync(string name, CancellationToken cancellationToken)
    {
        var letters = Letters(name);
        var found = new List<Audiobook>();
        foreach (var book in books)
        {
            // Cheap first look, so that only a few of the library's books are compared in full.
            var title = Letters(book.Title?.Split(':')[0]);
            if (title.Length == 0 || !letters.Contains(title, StringComparison.Ordinal))
            {
                continue;
            }

            if (WatchedFolderName.IsExactly(name, book))
            {
                found.Add(book);
                continue;
            }

            var assessment = await scoring.ScoreAsync(
                book,
                [new SearchResult { Id = "watched-folder", Title = name }],
                book.QualityProfile ?? new QualityProfile(),
                cancellationToken);
            if (assessment.Candidates.Any(candidate =>
                candidate.Identity.IsConfirmed && candidate.Compatibility.IsCompatible))
            {
                found.Add(book);
            }
        }

        return found;
    }

    private static string Letters(string? text) =>
        string.Concat((text ?? string.Empty).Where(char.IsLetterOrDigit)).ToUpperInvariant();
}

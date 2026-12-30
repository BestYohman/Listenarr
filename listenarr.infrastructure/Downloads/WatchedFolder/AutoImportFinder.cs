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

using Microsoft.Extensions.Logging.Abstractions;

namespace Listenarr.Infrastructure.Downloads.WatchedFolder;

/// <summary>What Audible has for a folder's files.</summary>
/// <param name="Record">The book, when it is sure.</param>
/// <param name="Problem">Why it is not sure.</param>
internal sealed record AutoImportFind(AudibleBookMetadata? Record, string? Problem = null);

/// <summary>
/// Finds the Audible record of files that Listenarr knows nothing about. The title and author must both agree, and
/// the running time as well when it is known, so that half a book or another recording is not taken for the book.
/// </summary>
internal sealed class AutoImportFinder(
    AudibleService audible,
    IAudiobookMetadataService records,
    IAutomaticSearchScoringService scoring,
    IMetadataService metadata,
    string region,
    string? language)
{
    /// <summary>How much shorter or longer than Audible says a recording may be.</summary>
    private const double Shortest = 0.8;
    private const double Longest = 1.25;

    /// <summary>Two recordings this close in length cannot be told apart by it.</summary>
    private const double SameLength = 0.02;

    private const int MostGuesses = 4;

    private static readonly MetadataConverters Converters = new(null, NullLogger<MetadataConverters>.Instance);

    /// <summary>What the names and tags say the book is, the likeliest first.</summary>
    public static IReadOnlyList<WatchedFolderName.Reading> Guesses(WatchedBookFolder folder, AudioMetadata? tags)
    {
        var guesses = new List<WatchedFolderName.Reading>();
        var author = string.IsNullOrWhiteSpace(tags?.AlbumArtist) ? tags?.Artist : tags.AlbumArtist;
        var title = string.IsNullOrWhiteSpace(tags?.Album) ? tags?.Title : tags.Album;
        if (!string.IsNullOrWhiteSpace(author) && !string.IsNullOrWhiteSpace(title))
        {
            guesses.AddRange(WatchedFolderName.Readings($"{author} - {title}").Take(1));
        }

        guesses.AddRange(folder.Names.Select(WatchedFolderName.Readings).Where(found => found.Count > 0).Select(found => found[0]));
        guesses.AddRange(folder.Names.SelectMany(name => WatchedFolderName.Readings(name).Skip(1)));
        return [.. guesses
            .Where(guess => guess.Author.Any(char.IsLetter) && guess.Title.Any(char.IsLetterOrDigit))
            .DistinctBy(guess => (guess.Author.ToUpperInvariant(), guess.Title.ToUpperInvariant()))
            .Take(MostGuesses)];
    }

    /// <summary>The record of an ASIN, or null when Audible has none in this region.</summary>
    public async Task<AudibleBookMetadata?> RecordAsync(string asin, string inRegion)
    {
        var found = await records.GetMetadataAsync(asin, inRegion);
        if (found?.Metadata is not { } record || string.IsNullOrWhiteSpace(record.Title))
        {
            return null;
        }

        var book = Converters.ConvertAudibleToMetadata(record, asin);
        book.Region ??= inRegion;
        return book;
    }

    /// <summary>Whether the audio is about as long as the book. True when either length is unknown.</summary>
    public static bool HasLengthOf(TimeSpan? length, int? runtimeMinutes) =>
        length is not { } known || runtimeMinutes is not > 0
        || known.TotalMinutes / runtimeMinutes.Value is >= Shortest and <= Longest;

    public async Task<AutoImportFind> FindAsync(
        WatchedBookFolder folder,
        AudioMetadata? tags,
        TimeSpan? length,
        CancellationToken cancellationToken)
    {
        if (!string.IsNullOrWhiteSpace(tags?.Asin)
            && await RecordAsync(tags.Asin.Trim(), region) is { } tagged
            && (await FitAsync(folder, [tagged], cancellationToken)).Count > 0
            && HasLengthOf(length, tagged.Runtime))
        {
            return new AutoImportFind(tagged);
        }

        var otherLength = false;
        foreach (var guess in Guesses(folder, tags))
        {
            var shortTitle = guess.Title.Split([':', '(', '['])[0].Trim();
            foreach (var (title, inLanguage) in new[]
            {
                (guess.Title, language),
                (shortTitle.Length > 0 ? shortTitle : guess.Title, null)
            }.Distinct())
            {
                cancellationToken.ThrowIfCancellationRequested();
                var response = await audible.SearchCatalogByTitleAndAuthorAsync(title, guess.Author, 25, region, inLanguage);
                if (response == null || response.ProviderUnavailable)
                {
                    return new AutoImportFind(null, "Audible did not answer. Listenarr will try again in 30 minutes.");
                }

                var found = (response.Results ?? [])
                    .Where(result => !string.IsNullOrWhiteSpace(result.Asin) && !string.IsNullOrWhiteSpace(result.Title))
                    .Select(ToMetadata)
                    .ToList();
                var fits = await FitAsync(folder, found, cancellationToken);
                var ofLength = fits.Where(book => HasLengthOf(length, book.Runtime)).ToList();
                otherLength |= fits.Count > 0 && ofLength.Count == 0;
                if (ofLength.Count > 0)
                {
                    return Pick(ofLength, length, tags) is { } picked
                        ? new AutoImportFind(await RecordAsync(picked.Asin!, region) ?? picked)
                        : new AutoImportFind(null, "Audible has more than one recording of this book. Choose the right one.");
                }
            }
        }

        return new AutoImportFind(null, otherLength
            ? "The book was found, but its length is very different from these files. Some may be missing. Choose the book if it is right."
            : "No sure match on Audible. Choose the book.");
    }

    private async Task<List<AudibleBookMetadata>> FitAsync(
        WatchedBookFolder folder,
        IReadOnlyList<AudibleBookMetadata> found,
        CancellationToken cancellationToken)
    {
        // The records are not in the library, so number them to know them again.
        var books = found.Select((record, index) =>
        {
            var book = record.ToAudiobook();
            book.Id = index + 1;
            return book;
        }).ToList();
        var fits = await new WatchedFolderMatcher(scoring, metadata, books).FindAsync(folder, cancellationToken);
        return [.. fits.Select(book => found[book.Id - 1])];
    }

    private static AudibleBookMetadata? Pick(List<AudibleBookMetadata> books, TimeSpan? length, AudioMetadata? tags)
    {
        double Off(AudibleBookMetadata book) => length is { } known && book.Runtime is > 0
            ? Math.Abs(known.TotalMinutes / book.Runtime.Value - 1)
            : 1;

        var best = books.OrderBy(Off).First();
        var asLikely = books.Where(book => Off(book) - Off(best) <= SameLength).ToList();
        if (asLikely.All(book => HasSameReader(book, best)))
        {
            return best;
        }

        var narrated = asLikely.Where(book => (book.Narrators ?? [])
            .Any(name => tags?.Narrator?.Contains(name, StringComparison.OrdinalIgnoreCase) == true)).ToList();
        return narrated.Count > 0 && narrated.All(book => HasSameReader(book, narrated[0])) ? narrated[0] : null;
    }

    private static bool HasSameReader(AudibleBookMetadata left, AudibleBookMetadata right) =>
        (left.Narrators ?? []).Intersect(right.Narrators ?? [], StringComparer.OrdinalIgnoreCase).Any()
        || (left.Narrators ?? []).Count == 0 && (right.Narrators ?? []).Count == 0;

    private AudibleBookMetadata ToMetadata(AudibleSearchResult result) => Converters.ConvertAudibleToMetadata(
        new AudibleBookResponse
        {
            Asin = result.Asin,
            Title = result.Title,
            Subtitle = result.Subtitle,
            Authors = result.Authors,
            Narrators = result.Narrators,
            Publisher = result.Publisher,
            ImageUrl = result.ImageUrl,
            LengthMinutes = result.LengthMinutes ?? result.RuntimeLengthMin ?? result.RuntimeMinutes,
            Language = result.Language,
            Genres = result.Genres,
            Series = result.Series,
            ReleaseDate = result.ReleaseDate,
            Isbn = result.Isbn,
            Region = region,
            BookFormat = result.BookFormat
        },
        result.Asin!);
}

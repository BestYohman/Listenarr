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
using System.Text;

namespace Listenarr.Application.Audiobooks.Catalog
{
    /// <summary>
    /// Audible often sells one recording as two products, for instance a US and a UK one that differ
    /// only in ASIN and ISBN (and now and then in title: "Sorcerer's Stone", "Philosopher's Stone").
    /// An author or series catalogue would show that book twice, and monitoring would add it twice.
    /// </summary>
    internal static class DuplicateListings
    {
        /// <summary>
        /// Keeps one listing per recording: the one that is in the library, else the first. Listings
        /// count as one recording only if length, narrators, author and language agree, so other
        /// narrations and abridged versions stay.
        /// </summary>
        public static async Task<List<AudibleSearchResult>> MergeAsync(
            List<AudibleSearchResult> books,
            Func<Task<List<Audiobook>>> loadLibrary)
        {
            var recordings = GroupByRecording(books);
            if (recordings.All(recording => recording.Count == 1))
            {
                return books;
            }

            var library = await loadLibrary() ?? [];
            var dropped = new HashSet<AudibleSearchResult>(ReferenceEqualityComparer.Instance);
            foreach (var recording in recordings.Where(recording => recording.Count > 1))
            {
                var kept = ListingsToKeep(recording, library);
                dropped.UnionWith(recording.Where(book => !kept.Contains(book)));
            }

            return books.Where(book => !dropped.Contains(book)).ToList();
        }

        private static List<List<AudibleSearchResult>> GroupByRecording(List<AudibleSearchResult> books)
        {
            var recordings = new List<List<AudibleSearchResult>>();
            foreach (var book in books)
            {
                var recording = recordings.FirstOrDefault(candidate => IsSameRecording(candidate[0], book));
                if (recording == null)
                {
                    recordings.Add([book]);
                }
                else
                {
                    recording.Add(book);
                }
            }

            return recordings;
        }

        private static List<AudibleSearchResult> ListingsToKeep(
            List<AudibleSearchResult> recording,
            List<Audiobook> library)
        {
            // Both listings can be in the library as two books; then both stay visible.
            var byAsin = recording
                .Where(book => Key(book.Asin).Length > 0 && library.Any(owned => Key(owned.Asin) == Key(book.Asin)))
                .ToList();
            if (byAsin.Count > 0)
            {
                return byAsin;
            }

            var owned = recording.FirstOrDefault(book => library.Any(candidate => IsListingOf(candidate, book)));
            return [owned ?? recording[0]];
        }

        private static bool IsListingOf(Audiobook owned, AudibleSearchResult book)
        {
            var isbn = Key(book.Isbn);
            if (isbn.Length > 0 && (owned.Isbn ?? []).Any(value => Key(value) == isbn))
            {
                return true;
            }

            return Key(book.Title).Length > 0 &&
                Key(owned.Title) == Key(book.Title) &&
                Keys(owned.Authors).Overlaps(Keys(book.Authors?.Select(author => author.Name)));
        }

        private static bool IsSameRecording(AudibleSearchResult first, AudibleSearchResult second)
        {
            if (Runtime(first) is not > 0 ||
                Runtime(second) is not > 0 ||
                Math.Abs(Runtime(first)!.Value - Runtime(second)!.Value) > 1 ||
                Key(first.Language) != Key(second.Language) ||
                !Keys(first.Authors?.Select(author => author.Name))
                    .Overlaps(Keys(second.Authors?.Select(author => author.Name))))
            {
                return false;
            }

            var narrators = Keys(first.Narrators?.Select(narrator => narrator.Name));
            if (narrators.Count == 0 ||
                !narrators.SetEquals(Keys(second.Narrators?.Select(narrator => narrator.Name))) ||
                Numbers(first.Title) != Numbers(second.Title))
            {
                return false;
            }

            var samePlace = IsAtSamePlaceInSeries(first, second);
            if (Key(first.Title) == Key(second.Title))
            {
                return samePlace != false;
            }

            // Another title needs more proof: the same place in the series and the same release day.
            return samePlace == true &&
                !string.IsNullOrWhiteSpace(first.ReleaseDate) &&
                string.Equals(first.ReleaseDate, second.ReleaseDate, StringComparison.OrdinalIgnoreCase);
        }

        /// <summary>Null when the two share no series in which both have a number.</summary>
        private static bool? IsAtSamePlaceInSeries(AudibleSearchResult first, AudibleSearchResult second)
        {
            var places = (
                from one in first.Series ?? []
                from other in second.Series ?? []
                where Key(one.Name).Length > 0 &&
                    Key(one.Name) == Key(other.Name) &&
                    !string.IsNullOrWhiteSpace(one.Position) &&
                    !string.IsNullOrWhiteSpace(other.Position)
                select one.Position.Trim() == other.Position.Trim()).ToList();

            return places.Count == 0 ? null : places.All(same => same);
        }

        private static int? Runtime(AudibleSearchResult book) =>
            book.LengthMinutes ?? book.RuntimeLengthMin ?? book.RuntimeMinutes;

        private static string Numbers(string? title) =>
            string.Join(' ', new string((title ?? string.Empty)
                .Select(character => char.IsDigit(character) ? character : ' ')
                .ToArray()).Split(' ', StringSplitOptions.RemoveEmptyEntries));

        private static HashSet<string> Keys(IEnumerable<string?>? values) =>
            (values ?? []).Select(Key).Where(key => key.Length > 0).ToHashSet(StringComparer.Ordinal);

        private static string Key(string? value) =>
            new((value ?? string.Empty)
                .Normalize(NormalizationForm.FormD)
                .Where(character =>
                    char.IsLetterOrDigit(character) &&
                    CharUnicodeInfo.GetUnicodeCategory(character) != UnicodeCategory.NonSpacingMark)
                .Select(char.ToLowerInvariant)
                .ToArray());
    }
}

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
using Listenarr.Tests.Builders;
using Listenarr.Tests.Common;

namespace Listenarr.Tests.Features.Application.Audiobooks.Catalog
{
    [Trait("Name", "DuplicateListingsTests")]
    [Trait("Category", "SeriesCatalogService")]
    public class DuplicateListingsTests : BaseTests
    {
        private const string SeriesName = "Harry Potter (Full-Cast Editions)";

        [Fact]
        public async Task MergeAsync_TwoListingsOfOneRecording_KeepsTheFirst()
        {
            // Given: what Audible US returns, the US and the UK product of each book
            var books = new List<AudibleSearchResult>
            {
                Listing("B0F14RPXHR", "Harry Potter and the Sorcerer\u2019s Stone (Full-Cast Edition)", "1", 521, "2025-11-04"),
                Listing("B0F14XST77", "Harry Potter and the Philosopher\u2019s Stone (Full-Cast Edition)", "1", 521, "2025-11-04"),
                Listing("B0F154ZCSN", "Harry Potter and the Chamber of Secrets (Full-Cast Edition)", "2", 577, "2025-12-16"),
                Listing("B0F1553GZJ", "Harry Potter and the Chamber of Secrets (Full-Cast Edition)", "2", 577, "2025-12-16"),
            };

            // When
            var merged = await DuplicateListings.MergeAsync(books, () => Library());

            // Then
            Assert.Equal(["B0F14RPXHR", "B0F154ZCSN"], merged.Select(book => book.Asin));
        }

        [Theory]
        [InlineData("B0F14XST77", "Some other title")]
        [InlineData(null, "Harry Potter and the Philosopher's Stone (Full-Cast Edition)")]
        public async Task MergeAsync_OneListingIsInTheLibrary_KeepsThatOne(string? ownedAsin, string ownedTitle)
        {
            // Given
            var books = new List<AudibleSearchResult>
            {
                Listing("B0F14RPXHR", "Harry Potter and the Sorcerer\u2019s Stone (Full-Cast Edition)", "1", 521, "2025-11-04"),
                Listing("B0F14XST77", "Harry Potter and the Philosopher\u2019s Stone (Full-Cast Edition)", "1", 521, "2025-11-04"),
            };
            var owned = new Audiobook { Title = ownedTitle, Asin = ownedAsin, Authors = ["J.K. Rowling"] };

            // When
            var merged = await DuplicateListings.MergeAsync(books, () => Library(owned));

            // Then
            Assert.Equal("B0F14XST77", Assert.Single(merged).Asin);
        }

        [Fact]
        public async Task MergeAsync_BothListingsAreInTheLibrary_KeepsBoth()
        {
            // Given
            var books = new List<AudibleSearchResult>
            {
                Listing("ASIN1", "Chamber of Secrets", "2", 577, "2025-12-16"),
                Listing("ASIN2", "Chamber of Secrets", "2", 577, "2025-12-16"),
            };

            // When
            var merged = await DuplicateListings.MergeAsync(
                books,
                () => Library(new Audiobook { Asin = "ASIN1" }, new Audiobook { Asin = "ASIN2" }));

            // Then
            Assert.Equal(2, merged.Count);
        }

        [Theory]
        [InlineData("Chamber of Secrets", "2", 700, "2025-12-16", "Full Cast", "english")] // another length
        [InlineData("Chamber of Secrets", "2", 577, "2025-12-16", "Jim Dale", "english")] // another narrator
        [InlineData("Chamber of Secrets", "2", 577, "2025-12-16", "Full Cast", "german")] // another language
        [InlineData("Chamber of Secrets", "3", 577, "2025-12-16", "Full Cast", "english")] // another place in the series
        [InlineData("Another Title", "2", 577, "2026-12-16", "Full Cast", "english")] // another title and day
        [InlineData("Chamber of Secrets 2", "2", 577, "2025-12-16", "Full Cast", "english")] // another part
        public async Task MergeAsync_DifferentRecordings_KeepsBothWithoutReadingTheLibrary(
            string title,
            string position,
            int runtime,
            string releaseDate,
            string narrator,
            string language)
        {
            // Given
            var books = new List<AudibleSearchResult>
            {
                Listing("ASIN1", "Chamber of Secrets", "2", 577, "2025-12-16"),
                Listing("ASIN2", title, position, runtime, releaseDate, narrator, language),
            };
            var libraryReads = 0;

            // When
            var merged = await DuplicateListings.MergeAsync(books, () =>
            {
                libraryReads++;
                return Library();
            });

            // Then
            Assert.Equal(2, merged.Count);
            Assert.Equal(0, libraryReads);
        }

        private static Task<List<Audiobook>> Library(params Audiobook[] books) => Task.FromResult(books.ToList());

        private static AudibleSearchResult Listing(
            string asin,
            string title,
            string position,
            int runtime,
            string releaseDate,
            string narrator = "Full Cast",
            string language = "english") =>
            new AudibleSearchResultBuilder()
                .WithAsin(asin)
                .WithTitle(title)
                .WithAuthor("J.K. Rowling")
                .WithNarrator(narrator)
                .WithLanguage(language)
                .WithRuntime(runtime)
                .WithReleaseDate(releaseDate)
                .WithSeries(SeriesName, position)
                .Build();
    }
}

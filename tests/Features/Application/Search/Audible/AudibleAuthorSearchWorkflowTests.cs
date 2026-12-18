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
using Listenarr.Tests.Common;
using Microsoft.Extensions.Logging.Abstractions;

namespace Listenarr.Tests.Features.Application.Search.Audible
{
    [Trait("Name", nameof(AudibleAuthorSearchWorkflowTests))]
    [Trait("Category", "Search")]
    public sealed class AudibleAuthorSearchWorkflowTests : BaseTests, IDisposable
    {
        private readonly HttpClient _httpClient = new();
        private readonly Mock<AudibleService> _audible;

        public AudibleAuthorSearchWorkflowTests()
        {
            _audible = new Mock<AudibleService>(_httpClient, Mock.Of<ILogger<AudibleService>>()) { CallBase = false };
        }

        public void Dispose() => _httpClient.Dispose();

        [Fact]
        public async Task TrySearchAsync_TitleNotOnTheAuthorsPage_FindsItInTheCatalogue()
        {
            // Given: the author's first books are others
            AuthorPage(Book("B000000001", "Another Book"));
            Catalogue(Book("B000000002", "Together Alone"), Book("B000000003", "Something Else"));

            // When
            var results = await Workflow().TrySearchAsync("AUTHOR_TITLE", "Barbara Delinsky", "Together Alone", null, 10, "us", "english");

            // Then
            Assert.Equal("B000000002", Assert.Single(results!).Asin);
        }

        [Fact]
        public async Task TrySearchAsync_AuthorWithoutAPage_FindsTheBookInTheCatalogue()
        {
            // Given
            AuthorPage();
            Catalogue(Book("B000000004", "Must Love Dogs", "New Leash on Life"));

            // When
            var results = await Workflow().TrySearchAsync("AUTHOR_TITLE", "Claire Cook", "Must Love Dogs: New Leash on Life", null, 10, "us", "english");

            // Then
            Assert.Equal("B000000004", Assert.Single(results!).Asin);
        }

        [Fact]
        public async Task TrySearchAsync_TitleInTheCatalogue_DoesNotReadTheAuthorsPages()
        {
            // Given: an author with hundreds of books, ten to a page
            Catalogue(Book("B000000005", "Changes"));

            // When
            var results = await Workflow().TrySearchAsync("AUTHOR_TITLE", "Danielle Steel", "Changes", null, 10, "us", "english");

            // Then
            Assert.Single(results!);
            _audible.Verify(audible => audible.SearchByAuthorAsync(
                It.IsAny<string>(), It.IsAny<int>(), It.IsAny<int>(), It.IsAny<string>(), It.IsAny<string?>()), Times.Never);
        }

        [Fact]
        public async Task TrySearchAsync_TitleOnlyOnTheAuthorsPage_FindsItThere()
        {
            // Given
            Catalogue();
            AuthorPage(Book("B000000006", "Life's a Beach"));

            // When
            var results = await Workflow().TrySearchAsync("AUTHOR_TITLE", "Claire Cook", "Life's a Beach", null, 10, "us", "english");

            // Then
            Assert.Equal("B000000006", Assert.Single(results!).Asin);
        }

        private AudibleAuthorSearchWorkflow Workflow() => new(
            _audible.Object,
            new AudibleAuthorPageCollector(_audible.Object, NullLogger<AudibleAuthorPageCollector>.Instance),
            new MetadataConverters(Mock.Of<IImageCacheService>(), NullLogger<MetadataConverters>.Instance),
            NullLogger<AudibleAuthorSearchWorkflow>.Instance);

        private void AuthorPage(params AudibleSearchResult[] books) =>
            _audible
                .Setup(audible => audible.SearchByAuthorAsync(It.IsAny<string>(), 1, It.IsAny<int>(), It.IsAny<string>(), It.IsAny<string?>()))
                .ReturnsAsync(new AudibleSearchResponse { Results = books.ToList(), TotalResults = books.Length });

        private void Catalogue(params AudibleSearchResult[] books) =>
            _audible
                .Setup(audible => audible.SearchCatalogByTitleAndAuthorAsync(It.IsAny<string>(), It.IsAny<string>(), It.IsAny<int>(), "us", "english"))
                .ReturnsAsync(new AudibleSearchResponse { Results = books.ToList(), TotalResults = books.Length });

        private static AudibleSearchResult Book(string asin, string title, string? subtitle = null) => new()
        {
            Asin = asin,
            Title = title,
            Subtitle = subtitle,
            Language = "english",
            Authors = [new AudibleAuthor { Name = "Claire Cook" }]
        };
    }
}

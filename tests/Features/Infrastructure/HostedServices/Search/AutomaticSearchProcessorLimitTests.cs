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
using Listenarr.Application.Mapping;
using Listenarr.Tests.Builders;
using Listenarr.Tests.Common;
using Microsoft.Extensions.Logging.Abstractions;

namespace Listenarr.Tests.Features.Infrastructure.HostedServices.Search
{
    [Trait("Name", nameof(AutomaticSearchProcessorLimitTests))]
    [Trait("Category", "Infrastructure")]
    public sealed class AutomaticSearchProcessorLimitTests : BaseTests
    {
        private readonly Mock<ISearchService> _search = new();

        // A whole series or an imported list can be hundreds of books without files.
        [Theory]
        [InlineData(9, false, true)]
        [InlineData(10, false, false)]
        [InlineData(10, true, true)]
        public async Task RunCycleAsync_BookWithoutFiles_WaitsWhileTenDownloadsAreActive(int active, bool stalled, bool isSearched)
        {
            // Given
            _search.Setup(search => search.SearchAsync(
                    It.IsAny<string>(),
                    It.IsAny<string?>(),
                    It.IsAny<List<string>?>(),
                    It.IsAny<SearchSortBy>(),
                    It.IsAny<SearchSortDirection>(),
                    It.IsAny<bool>()))
                .ReturnsAsync(new List<SearchResult>());
            Init(builder => builder.WithSingleton(_search.Object));
            var audiobook = await _audiobookRepository.AddAsync(new AudiobookBuilder()
                .WithTitle("Artemis")
                .WithAuthor("Andy Weir")
                .WithMonitored()
                .WithQualityProfile(new QualityProfile { Name = "Any" })
                .Build());
            for (var index = 0; index < active; index++)
            {
                // A torrent nobody shares, grabbed an hour ago, is not about to finish.
                var download = new DownloadBuilder()
                    .WithId($"download-{index}")
                    .WithStatus(DownloadStatus.Downloading)
                    .WithStartDate(stalled ? DateTime.UtcNow.AddHours(-1) : DateTime.UtcNow)
                    .Build();
                download.SetMetadata(StalledDownloads.StalledKey, stalled);
                await _downloadRepository.AddAsync(download);
            }

            // When
            await new AutomaticSearchProcessor(
                NullLogger<AutomaticSearchProcessor>.Instance,
                _provider.GetRequiredService<IServiceScopeFactory>()).RunCycleAsync(CancellationToken.None);

            // Then: a book that waited is not marked as searched, so the next cycle takes it
            Assert.Equal(isSearched, _search.Invocations.Count > 0);
            var saved = await _audiobookRepository.GetByIdSnapshotAsync(audiobook.Id);
            Assert.Equal(isSearched, saved!.LastSearchTime != null);
        }
    }
}

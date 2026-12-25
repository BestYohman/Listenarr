/*
 * Listenarr - Audiobook Management System
 * Copyright (C) 2024-2026 Listenarr Contributors
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published
 * by the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 */

using Listenarr.Tests.Builders;
using Listenarr.Tests.Common;
using Microsoft.EntityFrameworkCore;
using Microsoft.Extensions.Logging.Abstractions;

namespace Listenarr.Tests.Features.Infrastructure.HostedServices.Search
{
    // One pass over a large library takes hours, so a quality profile is easily changed while it runs.
    [Trait("Name", "AutomaticSearchProcessorProfileChangeTests")]
    [Trait("Category", "Infrastructure")]
    public sealed class AutomaticSearchProcessorProfileChangeTests : BaseTests
    {
        [Fact]
        public async Task RunCycleAsync_ProfileChangedDuringThePass_LaterBooksAreStillDownloaded()
        {
            // Given: two books due, and a profile that someone changes while the first is searched
            var changed = false;
            var search = new Mock<ISearchService>();
            search.Setup(s => s.SearchAsync(
                    It.IsAny<string>(),
                    It.IsAny<string?>(),
                    It.IsAny<List<string>?>(),
                    It.IsAny<SearchSortBy>(),
                    It.IsAny<SearchSortDirection>(),
                    It.IsAny<bool>()))
                .Returns(async (string query, string? _, List<string>? _, SearchSortBy _, SearchSortDirection _, bool _) =>
                {
                    if (!changed)
                    {
                        changed = true;
                        await AllowLowerQualityAsync();
                    }

                    return new List<SearchResult>
                    {
                        new()
                        {
                            Title = query.StartsWith("Artemis", StringComparison.Ordinal)
                                ? "Andy Weir - Artemis - 2017 - M4B"
                                : "Stephen King - Revival - 2014 - M4B",
                            DownloadType = DirectDownloadMetadataKeys.ClientId
                        }
                    };
                });
            var download = new Mock<IDownloadService>();
            download.Setup(d => d.StartDownloadAsync(It.IsAny<SearchResult>(), It.IsAny<string>(), It.IsAny<int?>()))
                .ReturnsAsync("download-1");
            var quality = new Mock<IQualityProfileService>();
            quality.Setup(q => q.ScoreSearchResults(It.IsAny<List<SearchResult>>(), It.IsAny<QualityProfile>()))
                .ReturnsAsync((List<SearchResult> results, QualityProfile _) =>
                    results.Select(r => new QualityScore { SearchResult = r, TotalScore = 100 }).ToList());
            Init(builder =>
            {
                builder.WithSingleton(search.Object);
                builder.WithSingleton(download.Object);
                builder.WithSingleton(quality.Object);
            });
            var profile = await _qualityProfileRepository.AddAsync(new QualityProfile { Name = "Any" });
            var first = await SeedAsync("Artemis", "Andy Weir", profile.Id);
            var second = await SeedAsync("Revival", "Stephen King", profile.Id);

            // When
            await new AutomaticSearchProcessor(
                NullLogger<AutomaticSearchProcessor>.Instance,
                _provider.GetRequiredService<IServiceScopeFactory>()).RunCycleAsync(CancellationToken.None);

            // Then: the first was overtaken by the change and stays due, the second is not affected
            download.Verify(d => d.StartDownloadAsync(It.IsAny<SearchResult>(), It.IsAny<string>(), first), Times.Never);
            download.Verify(d => d.StartDownloadAsync(It.IsAny<SearchResult>(), It.IsAny<string>(), second), Times.Once);
            Assert.Null((await _audiobookRepository.GetByIdSnapshotAsync(first))!.LastSearchTime);
            Assert.NotNull((await _audiobookRepository.GetByIdSnapshotAsync(second))!.LastSearchTime);
        }

        private async Task AllowLowerQualityAsync()
        {
            var factory = _provider.GetRequiredService<IDbContextFactory<ListenArrDbContext>>();
            await using var db = await factory.CreateDbContextAsync();
            var profile = await db.QualityProfiles.SingleAsync(p => p.Name == "Any");
            profile.MinimumSize = 1;
            await db.SaveChangesAsync();
        }

        private async Task<int> SeedAsync(string title, string author, int profileId)
        {
            var book = new AudiobookBuilder()
                .WithTitle(title)
                .WithAuthor(author)
                .WithMonitored()
                .Build();
            book.QualityProfileId = profileId;
            return (await _audiobookRepository.AddAsync(book)).Id;
        }
    }
}

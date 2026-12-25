/*
 * Listenarr - Audiobook Management System
 * Copyright (C) 2024-2026 Listenarr Contributors
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published
 * by the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 */
using Microsoft.EntityFrameworkCore;

namespace Listenarr.Tests.Features.Infrastructure.ActivityHistory.Persistence
{
    public sealed class HistoryQueryRepositoryTests : IDisposable
    {
        private readonly ListenArrDbContext _db;
        private readonly EfHistoryRepository _repository;

        public HistoryQueryRepositoryTests()
        {
            _db = new ListenArrDbContext(new DbContextOptionsBuilder<ListenArrDbContext>()
                .UseInMemoryDatabase(Guid.NewGuid().ToString())
                .Options);
            _repository = new EfHistoryRepository(_db);
        }

        [Fact]
        public async Task QueryAsync_FiltersSortsAndPagesCanonicalHistory()
        {
            _db.History.AddRange(
                Entry("corr-1", HistoryEvents.ImportStarted, HistoryOutcome.Requested, DateTime.UtcNow.AddMinutes(-3)),
                Entry("corr-1", HistoryEvents.ImportRetry, HistoryOutcome.Retrying, DateTime.UtcNow.AddMinutes(-2)),
                Entry("corr-1", HistoryEvents.Imported, HistoryOutcome.Succeeded, DateTime.UtcNow.AddMinutes(-1)),
                Entry("corr-2", HistoryEvents.Imported, HistoryOutcome.Succeeded, DateTime.UtcNow));
            await _db.SaveChangesAsync();

            var page = await _repository.QueryAsync(new HistoryQuery
            {
                CorrelationId = "corr-1",
                SortDirection = "asc",
                Limit = 2
            });

            Assert.Equal(3, page.Total);
            Assert.Equal(2, page.Records.Count);
            Assert.Equal(HistoryEvents.ImportStarted, page.Records[0].EventType);
            Assert.Equal(HistoryEvents.ImportRetry, page.Records[1].EventType);
        }

        [Fact]
        public async Task QueryAsync_ByIndexerKindAndTitle_ReturnsTheMatchingGrabs()
        {
            // Given: two grabs from different indexers, and an import of the first book
            _db.Downloads.AddRange(
                new Download { Id = "aaaa1111", Title = "One Shot", Metadata = new() { ["Source"] = "abook.link", ["Quality"] = "MP3 64kbps" }, TotalSize = 300 << 20, AudiobookId = 7 },
                new Download { Id = "bbbb2222", Title = "The Chase", Metadata = new() { ["Source"] = "Knaben (Prowlarr)" } });
            _db.History.AddRange(
                Grab("AAAA1111", "Lee Child - One Shot"),
                Grab("BBBB2222", "Janet Evanovich - The Chase"),
                new History { DownloadId = "AAAA1111", EventType = HistoryEvents.Imported, Outcome = HistoryOutcome.Succeeded, SourceTitle = "Lee Child - One Shot" });
            await _db.SaveChangesAsync();

            // When
            var fromAbookLink = await _repository.QueryAsync(new HistoryQuery { Indexer = "ABOOK.LINK", EventTypes = ["Grabbed"] });
            var byTitle = await _repository.QueryAsync(new HistoryQuery { Search = "chase" });
            var facts = await _repository.GetDownloadFactsAsync(["AAAA1111", "unknown"]);

            // Then
            Assert.Equal("AAAA1111", Assert.Single(fromAbookLink.Records).DownloadId);
            Assert.Equal("BBBB2222", Assert.Single(byTitle.Records).DownloadId);
            var oneShot = Assert.Single(facts).Value;
            Assert.Equal("abook.link", oneShot.Indexer);
            Assert.Equal("MP3 64kbps", oneShot.Quality);
            Assert.Equal(300L << 20, oneShot.Size);
            Assert.Equal(7, oneShot.AudiobookId);
            Assert.Equal(["abook.link", "Knaben (Prowlarr)"], await _repository.GetDownloadIndexersAsync());
        }

        [Fact]
        public async Task GetDownloadFactsAsync_ACleanedUpDownloadKeepsWhatItsGrabRecorded()
        {
            // Given: the download record is gone, but its grab kept the release's facts
            var grab = Grab("CCCC3333", "Michael Connelly - The Lincoln Lawyer");
            grab.AudiobookId = 12;
            grab.Data = """{"Indexer":"The Pirate Bay (Prowlarr)","Quality":"MP3 64kbps","Size":209715200}""";
            _db.History.AddRange(
                grab,
                new History { DownloadId = "CCCC3333", EventType = HistoryEvents.Imported, Outcome = HistoryOutcome.Succeeded, SourceTitle = "The Lincoln Lawyer" });
            await _db.SaveChangesAsync();

            // When
            var facts = await _repository.GetDownloadFactsAsync(["CCCC3333"]);
            var fromPirateBay = await _repository.QueryAsync(new HistoryQuery { Indexer = "the pirate bay (prowlarr)" });

            // Then
            var lawyer = Assert.Single(facts).Value;
            Assert.Equal("The Pirate Bay (Prowlarr)", lawyer.Indexer);
            Assert.Equal("MP3 64kbps", lawyer.Quality);
            Assert.Equal(209715200L, lawyer.Size);
            Assert.Equal(12, lawyer.AudiobookId);
            Assert.Equal(2, fromPirateBay.Records.Count);
            Assert.Equal(["The Pirate Bay (Prowlarr)"], await _repository.GetDownloadIndexersAsync());
        }

        [Fact]
        public async Task GetByAudiobookIdAsync_FindsFailuresSavedWithoutTheirBook()
        {
            // Given: a failure and an import for book 7, and a failure for another book
            _db.Downloads.AddRange(
                new Download { Id = "dddd4444", Title = "One Shot", AudiobookId = 7 },
                new Download { Id = "eeee5555", Title = "The Chase", AudiobookId = 8 });
            _db.History.AddRange(
                new History { DownloadId = "DDDD4444", EventType = HistoryEvents.DownloadFailed, Outcome = HistoryOutcome.Failed },
                new History { DownloadId = "EEEE5555", EventType = HistoryEvents.DownloadFailed, Outcome = HistoryOutcome.Failed },
                new History { AudiobookId = 7, EventType = HistoryEvents.Imported, Outcome = HistoryOutcome.Succeeded },
                new History { EventType = HistoryEvents.ScanQueued, Outcome = HistoryOutcome.Requested });
            await _db.SaveChangesAsync();

            // When
            var history = await _repository.GetByAudiobookIdAsync(7);

            // Then
            Assert.Equal(
                [HistoryEvents.DownloadFailed, HistoryEvents.Imported],
                history.Select(entry => entry.EventType).Order());
        }

        private static History Grab(string downloadId, string title) => new()
        {
            DownloadId = downloadId,
            EventType = HistoryEvents.Grabbed,
            Outcome = HistoryOutcome.Succeeded,
            SourceTitle = title,
            AudiobookTitle = title
        };

        [Fact]
        public async Task DeleteAllAsync_RemovesAllHistoryIncludingFormerMoveScanRequests()
        {
            _db.History.AddRange(
                new History
                {
                    CorrelationId = "move:pending",
                    EventType = HistoryEvents.ScanQueued,
                    Outcome = HistoryOutcome.Requested,
                    Source = "Move"
                },
                Entry("ordinary", HistoryEvents.Imported, HistoryOutcome.Succeeded, DateTime.UtcNow));
            await _db.SaveChangesAsync();

            await _repository.DeleteAllAsync();

            Assert.Empty(await _db.History.AsNoTracking().ToListAsync());
        }

        [Fact]
        public async Task DeleteAsync_FormerMoveScanRequest_IsOrdinaryHistory()
        {
            var handoff = new History
            {
                CorrelationId = "move:protected",
                EventType = HistoryEvents.ScanQueued,
                Outcome = HistoryOutcome.Requested,
                Source = "Move"
            };
            _db.History.Add(handoff);
            await _db.SaveChangesAsync();

            Assert.True(await _repository.DeleteAsync(handoff.Id));
            Assert.False(await _db.History.AnyAsync(history => history.Id == handoff.Id));
        }

        [Fact]
        public async Task DeleteAsync_TerminalScan_DoesNotDeleteOtherAuditEvents()
        {
            var handoff = new History
            {
                CorrelationId = "move:terminal",
                EventType = HistoryEvents.ScanQueued,
                Outcome = HistoryOutcome.Requested,
                Source = "Move"
            };
            var terminal = new History
            {
                CorrelationId = "move:terminal",
                EventType = HistoryEvents.ScanCompleted,
                Outcome = HistoryOutcome.Succeeded,
                Source = "LibraryScan"
            };
            _db.History.AddRange(handoff, terminal);
            await _db.SaveChangesAsync();

            Assert.True(await _repository.DeleteAsync(terminal.Id));
            Assert.True(await _db.History.AnyAsync(history => history.Id == handoff.Id));
            Assert.False(await _db.History.AnyAsync(history => history.Id == terminal.Id));
        }

        private static History Entry(string correlationId, string eventType, HistoryOutcome outcome, DateTime timestamp) =>
            new()
            {
                CorrelationId = correlationId,
                EventType = eventType,
                Outcome = outcome,
                Timestamp = timestamp,
                DownloadId = correlationId
            };

        public void Dispose() => _db.Dispose();
    }
}
